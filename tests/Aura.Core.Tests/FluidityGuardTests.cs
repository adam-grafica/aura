using Aura.Core.Governance;
using Aura.Core.Sensors;

namespace Aura.Core.Tests;

public class FluidityGuardTests
{
    private static FluidityGuard Build(TimeSpan? enter = null, TimeSpan? release = null) =>
        new(new FluidityThresholds
        {
            EnterDwell = enter ?? TimeSpan.FromSeconds(3),
            ReleaseDwell = release ?? TimeSpan.FromSeconds(15)
        });

    private static readonly DateTimeOffset T0 = new(2026, 12, 5, 12, 0, 0, TimeSpan.Zero);

    private static PressureSample Q(double queue, double dpc = 0) => new(queue, dpc);

    [Fact]
    public void Calm_WhenQueueIsLow()
    {
        var guard = Build();
        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(0.5), T0));
        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(1.0), T0.AddSeconds(1)));
    }

    [Fact]
    public void SingleSpike_DoesNotEscalate()
    {
        var guard = Build();
        guard.Update(Q(1), T0);

        // Un solo muestreo por encima del umbral no basta: la entrada exige 3 s sostenidos.
        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(6), T0.AddSeconds(1)));
        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(1), T0.AddSeconds(2)));
    }

    [Fact]
    public void SustainedPressure_EscalatesToElevated()
    {
        var guard = Build();
        guard.Update(Q(1), T0);

        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(5), T0.AddSeconds(1)));
        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(5), T0.AddSeconds(2)));
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(5), T0.AddSeconds(4)));
    }

    [Fact]
    public void QueueOfEight_IsCritical()
    {
        var guard = Build();
        guard.Update(Q(1), T0);
        guard.Update(Q(9), T0.AddSeconds(1));
        Assert.Equal(FluidityLevel.Critical, guard.Update(Q(9), T0.AddSeconds(4)));
    }

    [Fact]
    public void HighDpc_EscalatesEvenWithShortQueue()
    {
        var guard = Build();
        guard.Update(Q(1, 1), T0);
        guard.Update(Q(1, 13), T0.AddSeconds(1));
        Assert.Equal(FluidityLevel.Critical, guard.Update(Q(1, 13), T0.AddSeconds(4)));
    }

    [Fact]
    public void Release_RequiresSustainedCalm()
    {
        var guard = Build();
        guard.Update(Q(1), T0);
        guard.Update(Q(6), T0.AddSeconds(1));
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(6), T0.AddSeconds(4)));

        // Un hueco corto no libera.
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(0), T0.AddSeconds(5)));
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(0), T0.AddSeconds(15)));

        // Agotada la ventana de calma, sí.
        Assert.Equal(FluidityLevel.Calm, guard.Update(Q(0), T0.AddSeconds(21)));
    }

    [Fact]
    public void UnknownSample_DoesNotChangeLevel()
    {
        var guard = Build();
        guard.Update(Q(1), T0);
        guard.Update(Q(9), T0.AddSeconds(1));
        Assert.Equal(FluidityLevel.Critical, guard.Update(Q(9), T0.AddSeconds(4)));

        // Sin datos no se libera ni se sube: fail-open.
        Assert.Equal(FluidityLevel.Critical, guard.Update(new PressureSample(null, null), T0.AddSeconds(30)));
        Assert.Equal(FluidityLevel.Critical, guard.Update(new PressureSample(null, null), T0.AddSeconds(60)));
    }

    [Fact]
    public void HysteresisBand_HoldsLevel()
    {
        var guard = Build();
        guard.Update(Q(1), T0);
        guard.Update(Q(6), T0.AddSeconds(1));
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(6), T0.AddSeconds(4)));

        // Entre el umbral de liberación (2) y el de entrada (4) no se mueve.
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(3), T0.AddSeconds(30)));
        Assert.Equal(FluidityLevel.Elevated, guard.Update(Q(3), T0.AddSeconds(60)));
    }

    [Fact]
    public void DpcOnly_CanEscalateWithoutQueueData()
    {
        var guard = Build();
        guard.Update(new PressureSample(null, 1), T0);
        guard.Update(new PressureSample(null, 7), T0.AddSeconds(1));
        Assert.Equal(FluidityLevel.Elevated, guard.Update(new PressureSample(null, 7), T0.AddSeconds(4)));
    }
}