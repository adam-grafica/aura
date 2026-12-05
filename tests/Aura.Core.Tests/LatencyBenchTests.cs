using Aura.Core.Bench;

namespace Aura.Core.Tests;

public class LatencyBenchTests
{
    private static LatencyPhaseResult Phase(string priority, double p95, double load)
        => new("fase", priority, 1.0, p95, 2.0, 0, 1.0, load, 16);

    [Fact]
    public void Compare_PairsNormalWithHigh()
    {
        var results = new[] { Phase("normal", 20, 7.0), Phase("alta", 10, 7.1) };

        var (improvement, loadDelta, pairs) = LatencyBench.Compare(results);

        Assert.Equal(1, pairs);
        Assert.Equal(50.0, improvement);
        Assert.Equal(0.1, loadDelta);
    }

    [Fact]
    public void Compare_IgnoresUnpairedPhases()
    {
        var results = new[] { Phase("normal", 20, 7.0), Phase("alta", 10, 7.0), Phase("normal", 20, 7.0) };

        var (_, _, pairs) = LatencyBench.Compare(results);

        Assert.Equal(1, pairs);
    }

    [Fact]
    public void Compare_WithoutPairs_ReturnsNull()
        => Assert.Equal((null, null, 0), LatencyBench.Compare(new[] { Phase("alta", 10, 7.0) }));

    [Fact]
    public void Accept_RequiresFivePercent()
    {
        Assert.True(LatencyBench.Accept(5.0, 0));
        Assert.False(LatencyBench.Accept(4.9, 0));
        Assert.False(LatencyBench.Accept(null, 0));
    }

    [Fact]
    public void Accept_RejectsBackgroundStarvation()
    {
        // Gana latencia pero el fondo pierde casi un núcleo: el efecto no es gratis.
        Assert.False(LatencyBench.Accept(40.0, -0.6));
        Assert.True(LatencyBench.Accept(40.0, -0.4));
    }
}
