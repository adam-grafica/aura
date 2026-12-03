using Aura.Core;
using Aura.Core.Actuators;
using Aura.Core.Governance;
using Aura.Core.Tests.Fakes;

namespace Aura.Core.Tests;

public class GovernorTests
{
    private static (Governor Gov, FakeClock Clock, FakeSensor Sensor, FakeActuator Actuator, FakeEcoCoordinator Eco) Build(
        AuraConfig? config = null, bool ac = true, int brightness = 90)
    {
        var clock = new FakeClock();
        var sensor = new FakeSensor { Snapshot = FakeSensor.Make(ac: ac, brightness: brightness) };
        var actuator = new FakeActuator { Brightness = brightness };
        var eco = new FakeEcoCoordinator();
        var governor = new Governor(config ?? new AuraConfig(), sensor, actuator, clock, new NullJournal(), eco);
        return (governor, clock, sensor, actuator, eco);
    }

    [Fact]
    public async Task Ac_EntersPerformance()
    {
        var (gov, _, _, actuator, _) = Build(ac: true);
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);
        Assert.Contains($"overlay:{OverlayGuids.Performance}", actuator.Calls);
    }

    [Fact]
    public async Task DcIdle_EntersEco()
    {
        var (gov, _, _, actuator, _) = Build(ac: false);
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
        Assert.Contains($"overlay:{OverlayGuids.Eco}", actuator.Calls);
    }

    [Fact]
    public async Task DcForegroundLoad_BurstsThenReturnsToEco()
    {
        var (gov, clock, sensor, actuator, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 30, totalCpu: 40);

        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);

        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 0, totalCpu: 5);
        clock.Advance(TimeSpan.FromSeconds(11));
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
        Assert.Equal(OverlayGuids.Eco, actuator.ActualOverlay);
    }

    [Fact]
    public async Task Burst_DoesNotDuplicateOverlayCalls()
    {
        var (gov, clock, sensor, actuator, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 40, totalCpu: 45);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);

        var afterBurst = actuator.Calls.Count(x => x.StartsWith("overlay:", StringComparison.Ordinal));
        clock.Advance(TimeSpan.FromSeconds(1));
        await gov.TickAsync(default);
        var afterAnotherTick = actuator.Calls.Count(x => x.StartsWith("overlay:", StringComparison.Ordinal));

        Assert.Equal(afterBurst, afterAnotherTick);
    }

    [Fact]
    public async Task Burst_RespectsCooldown_WhenForegroundStaysHot()
    {
        var (gov, clock, sensor, _, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 60, totalCpu: 60);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        // Pasada la rafaga, el foreground sigue caliente: no debe re-disparar durante el enfriamiento.
        clock.Advance(TimeSpan.FromSeconds(15));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);

        clock.Advance(TimeSpan.FromSeconds(30));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);

        // Cumplido el enfriamiento (2 min desde el fin de la rafaga), vuelve a permitir una rafaga.
        clock.Advance(TimeSpan.FromSeconds(90));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);
    }

    [Fact]
    public async Task Burst_HysteresisAvoidsFlappingAtThreshold()
    {
        var (gov, clock, sensor, _, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 25, totalCpu: 30);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        // Baja a 15% (por debajo del disparo, por encima del umbral de suelte): no debe re-disparar.
        clock.Advance(TimeSpan.FromSeconds(12));
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 15, totalCpu: 20);
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);

        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
    }

    [Fact]
    public async Task BatteryBelow25_ForcesEco()
    {
        var (gov, clock, sensor, _, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, battery: 20, foregroundCpu: 80, totalCpu: 90, active: true);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(10));
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
    }

    [Fact]
    public async Task ThermalAbove90_DowngradesToBalanced()
    {
        var (gov, clock, sensor, _, _) = Build(ac: true);
        sensor.Snapshot = FakeSensor.Make(ac: true, temperature: 95);

        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        clock.Advance(TimeSpan.FromSeconds(5));
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Balanced, gov.CurrentProfile);
    }

    [Fact]
    public async Task ThermalRecovery_RestoresPerformance()
    {
        var (gov, clock, sensor, _, _) = Build(ac: true);
        sensor.Snapshot = FakeSensor.Make(ac: true, temperature: 95);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(5));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Balanced, gov.CurrentProfile);

        sensor.Snapshot = FakeSensor.Make(ac: true, temperature: 70);
        clock.Advance(TimeSpan.FromSeconds(5));
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);
    }

    [Fact]
    public async Task Pause_NeverCallsActuator()
    {
        var (gov, _, _, actuator, eco) = Build(ac: true);
        gov.Mode = AuraMode.Pause;

        await gov.TickAsync(default);

        Assert.Empty(actuator.Calls);
        Assert.Equal(1, eco.ReleaseCalls);
    }

    [Fact]
    public async Task Drift_ReappliesAfterGrace()
    {
        var (gov, clock, _, actuator, _) = Build(ac: true);
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        actuator.SetActualOverlay(OverlayGuids.Eco);

        clock.Advance(TimeSpan.FromSeconds(60));
        await gov.TickAsync(default);
        Assert.Equal(OverlayGuids.Eco, actuator.ActualOverlay);

        clock.Advance(TimeSpan.FromSeconds(30));
        await gov.TickAsync(default);

        Assert.Equal(OverlayGuids.Performance, actuator.ActualOverlay);
    }

    [Fact]
    public async Task ManualBrightness_PausesBrightnessControlFor30Minutes()
    {
        var (gov, clock, sensor, actuator, _) = Build(ac: true, brightness: 100);
        await gov.TickAsync(default);
        Assert.Equal(90, actuator.Brightness);

        sensor.Snapshot = FakeSensor.Make(ac: true, brightness: 40);
        clock.Advance(TimeSpan.FromSeconds(20));
        await gov.TickAsync(default);
        Assert.True(gov.BrightnessIsManual);

        var brightnessCalls = actuator.BrightnessCalls.Count;
        sensor.Snapshot = FakeSensor.Make(ac: false, brightness: 40);
        clock.Advance(TimeSpan.FromSeconds(10));
        await gov.TickAsync(default);

        Assert.Equal(brightnessCalls, actuator.BrightnessCalls.Count);
        Assert.True(gov.BrightnessIsManual);

        clock.Advance(TimeSpan.FromMinutes(31));
        await gov.TickAsync(default);
        Assert.False(gov.BrightnessIsManual);
    }

    [Fact]
    public async Task EcoQos_IsRequestedOnlyOnBattery()
    {
        var ac = Build(ac: true);
        await ac.Gov.TickAsync(default);
        Assert.False(ac.Eco.LastEnable);

        var dc = Build(ac: false);
        await dc.Gov.TickAsync(default);
        Assert.True(dc.Eco.LastEnable);
    }

    [Fact]
    public async Task Hibernate_IsRequestedBelowCriticalBattery()
    {
        var (gov, _, sensor, _, _) = Build(ac: false);
        var requested = 0;
        gov.HibernateRequested += () => requested++;

        sensor.Snapshot = FakeSensor.Make(ac: false, battery: 4);
        await gov.TickAsync(default);

        Assert.Equal(1, requested);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
    }
}