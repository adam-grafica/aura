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


    private static (Governor Gov, FakeClock Clock, FakeSensor Sensor, FakeForegroundBoost Boost) BuildWithBoost(
        AuraConfig? config = null, bool ac = true, bool active = true, int pid = 100)
    {
        var clock = new FakeClock();
        var sensor = new FakeSensor { Snapshot = FakeSensor.Make(ac: ac, active: active, foregroundPid: pid) };
        var boost = new FakeForegroundBoost();
        var governor = new Governor(
            config ?? new AuraConfig(), sensor, new FakeActuator(), clock, new NullJournal(),
            new FakeEcoCoordinator(), boost);
        return (governor, clock, sensor, boost);
    }

    [Fact]
    public async Task Ac_ActiveUser_PrioritizesForeground()
    {
        var (gov, _, _, boost) = BuildWithBoost(ac: true, active: true, pid: 4242);
        await gov.TickAsync(default);

        Assert.Equal((4242, ForegroundBoostLevel.AboveNormal), Assert.Single(boost.Holds));
    }

    [Fact]
    public async Task HighConfig_UsesHighPriority()
    {
        var (gov, _, _, boost) = BuildWithBoost(new AuraConfig { ForegroundBoost = "high" });
        await gov.TickAsync(default);

        Assert.Equal(ForegroundBoostLevel.High, Assert.Single(boost.Holds).Level);
    }

    [Fact]
    public async Task Battery_NeverBoosts()
    {
        var (gov, _, _, boost) = BuildWithBoost(ac: false);
        await gov.TickAsync(default);

        Assert.Empty(boost.Holds);
        Assert.True(boost.Releases > 0);
    }

    [Fact]
    public async Task IdleUser_ReleasesForeground()
    {
        var (gov, _, sensor, boost) = BuildWithBoost(active: true);
        await gov.TickAsync(default);
        sensor.Snapshot = FakeSensor.Make(active: false);
        await gov.TickAsync(default);

        Assert.Single(boost.Holds);
        Assert.True(boost.Releases > 0);
    }

    [Fact]
    public async Task Pause_ReleasesForeground()
    {
        var (gov, _, _, boost) = BuildWithBoost(active: true);
        await gov.TickAsync(default);
        gov.Mode = AuraMode.Pause;
        await gov.TickAsync(default);

        Assert.True(boost.Releases > 0);
    }

    [Fact]
    public async Task OffConfig_DoesNotBoost()
    {
        var (gov, _, _, boost) = BuildWithBoost(new AuraConfig { ForegroundBoost = "off" });
        await gov.TickAsync(default);

        Assert.Empty(boost.Holds);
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
    public async Task DcSustainedLoad_StaysInPerformanceWithoutFlapping()
    {
        var (gov, clock, sensor, actuator, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 45, totalCpu: 55, active: true);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        var overlayCalls = actuator.Calls.Count(x => x.StartsWith("overlay:", StringComparison.Ordinal));

        // Seis minutos de carga sostenida: antes esto eran tres rafagas con su reentrada.
        for (var i = 0; i < 72; i++)
        {
            clock.Advance(TimeSpan.FromSeconds(5));
            await gov.TickAsync(default);
        }

        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);
        Assert.Equal(overlayCalls, actuator.Calls.Count(x => x.StartsWith("overlay:", StringComparison.Ordinal)));
    }

    [Fact]
    public async Task DcQuiet_ReleasesOnlyAfterCalmWindow()
    {
        var (gov, clock, sensor, _, _) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 45, totalCpu: 55, active: true);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 0, totalCpu: 3, active: false);

        // Un hueco corto dentro de la ventana no saca al equipo de Performance.
        clock.Advance(TimeSpan.FromSeconds(10));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        // Agotada la ventana de calma, vuelve a Eco.
        clock.Advance(TimeSpan.FromSeconds(15));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
    }

    [Fact]
    public async Task SustainedPressure_ReachesEcoCoordinator()
    {
        var (gov, clock, sensor, _, eco) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false, queueLength: 9);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(1));
        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(4));
        await gov.TickAsync(default);

        Assert.Equal(FluidityLevel.Critical, gov.Fluidity);
        Assert.True(eco.LastPressure);
    }

    [Fact]
    public async Task NoPressureData_KeepsEcoCalm()
    {
        var (gov, clock, sensor, _, eco) = Build(ac: false);
        sensor.Snapshot = FakeSensor.Make(ac: false);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(5));
        await gov.TickAsync(default);

        Assert.Equal(FluidityLevel.Calm, gov.Fluidity);
        Assert.False(eco.LastPressure);
    }
    [Fact]
    public async Task DcSingleTickSpike_DoesNotEnterPerformance()
    {
        var (gov, clock, sensor, _, _) = Build(ac: false);

        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 90, totalCpu: 95, active: true);
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);

        // El pico dura un solo muestreo, menos que la rampa de entrada.
        clock.Advance(TimeSpan.FromSeconds(1));
        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 0, totalCpu: 3, active: false);
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Eco, gov.CurrentProfile);
    }

    [Fact]
    public async Task DcOscillationAroundThreshold_DoesNotFlap()
    {
        var (gov, clock, sensor, actuator, _) = Build(ac: false);

        sensor.Snapshot = FakeSensor.Make(ac: false, foregroundCpu: 40, totalCpu: 45, active: true);
        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(2));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        var afterEntry = actuator.Calls.Count(x => x.StartsWith("overlay:", StringComparison.Ordinal));

        // Carga que oscila alrededor del umbral durante un minuto, con huecos mas cortos que la
        // ventana de calma: el perfil no debe reentrar ni volver a Eco.
        for (var i = 0; i < 20; i++)
        {
            var hot = i % 2 == 0;
            sensor.Snapshot = hot
                ? FakeSensor.Make(ac: false, foregroundCpu: 40, totalCpu: 45, active: true)
                : FakeSensor.Make(ac: false, foregroundCpu: 3, totalCpu: 8, active: false);
            clock.Advance(TimeSpan.FromSeconds(3));
            await gov.TickAsync(default);
        }

        Assert.Equal(afterEntry, actuator.Calls.Count(x => x.StartsWith("overlay:", StringComparison.Ordinal)));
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
    public async Task ThermalThrottling_DowngradesToBalanced()
    {
        var (gov, clock, sensor, _, _) = Build(ac: true);
        sensor.Snapshot = FakeSensor.Make(ac: true, throttleReasons: 0x01);

        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);

        clock.Advance(TimeSpan.FromSeconds(5));
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Balanced, gov.CurrentProfile);
    }

    [Fact]
    public async Task PowerLimitThrottling_IsNotTreatedAsThermal()
    {
        var (gov, clock, sensor, _, _) = Build(ac: true);

        // 0x02 = limite de potencia: parte normal del presupuesto turbo, no una averia termica.
        sensor.Snapshot = FakeSensor.Make(ac: true, throttleReasons: 0x02);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(6));
        await gov.TickAsync(default);

        Assert.Equal(PowerProfile.Performance, gov.CurrentProfile);
    }

    [Fact]
    public async Task ThermalThrottleCleared_RestoresPerformance()
    {
        var (gov, clock, sensor, _, _) = Build(ac: true);
        sensor.Snapshot = FakeSensor.Make(ac: true, throttleReasons: 0x01);

        await gov.TickAsync(default);
        clock.Advance(TimeSpan.FromSeconds(5));
        await gov.TickAsync(default);
        Assert.Equal(PowerProfile.Balanced, gov.CurrentProfile);

        sensor.Snapshot = FakeSensor.Make(ac: true, throttleReasons: 0);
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