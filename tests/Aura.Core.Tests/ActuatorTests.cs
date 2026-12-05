using Aura.Core;
using Aura.Core.Actuators;
using Aura.Core.EcoQos;

namespace Aura.Core.Tests;

public class ActuatorTests
{
    [Fact]
    public void OverlayGuids_MatchWindows()
    {
        Assert.Equal(Guid.Parse("ded574b5-45a0-4f42-8737-46345c09c238"), OverlayGuids.Performance);
        Assert.Equal(Guid.Parse("961cc777-2547-4f9d-8174-7d86181b8a7a"), OverlayGuids.Eco);
        Assert.Equal(Guid.Empty, OverlayGuids.Balanced);
    }

    [Fact]
    public void OverlayGuids_RoundTrip()
    {
        Assert.Equal(PowerProfile.Performance, OverlayGuids.From(OverlayGuids.Performance));
        Assert.Equal(PowerProfile.Eco, OverlayGuids.From(OverlayGuids.Eco));
        Assert.Equal(PowerProfile.Balanced, OverlayGuids.From(OverlayGuids.Balanced));
        Assert.Null(OverlayGuids.From(Guid.NewGuid()));
    }

    [Fact]
    public async Task DryRun_RecordsCalls()
    {
        var actuator = new DryRunActuator();
        await actuator.SetOverlayAsync(PowerProfile.Performance, default);
        await actuator.SetBrightnessAsync(55, default);
        await actuator.SetEcoQosAsync(1234, true, default);

        Assert.Contains($"overlay:{OverlayGuids.Performance}", actuator.Calls);
        Assert.Contains("brightness:55", actuator.Calls);
        Assert.Contains("ecoqos:1234:on", actuator.Calls);
    }

    [Fact]
    public async Task DryRun_ReportsActualOverlay()
    {
        var actuator = new DryRunActuator();
        await actuator.SetOverlayAsync(PowerProfile.Performance, default);
        Assert.Equal(PowerProfile.Performance, await actuator.GetActualOverlayAsync(default));
    }

    [Fact]
    public void Planner_SkipsForegroundTreeAndProtectedNames()
    {
        var processes = new[]
        {
            new ProcessInfo(100, "chrome"),
            new ProcessInfo(101, "chrome"),
            new ProcessInfo(200, "spotify"),
            new ProcessInfo(300, "onedrive"),
            new ProcessInfo(400, "explorer")
        };

        var curated = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "chrome", "spotify", "onedrive", "explorer" };
        var never = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "chrome", "explorer" };

        var result = EcoQosPlanner.Plan(processes, 100, new[] { 100, 101 }, curated, never);

        Assert.Equal(new[] { 200, 300 }, result.OrderBy(x => x).ToArray());
    }

    [Fact]
    public void Planner_UnderPressure_ExpandsToNormalProcesses()
    {
        var processes = new[]
        {
            new ProcessInfo(100, "chrome"),
            new ProcessInfo(200, "spotify"),
            new ProcessInfo(300, "consola-agente"),
            new ProcessInfo(400, "traycer")
        };

        var calm = EcoQosPlanner.Plan(processes, 0, Array.Empty<int>(), ProcessRuleSet.Default, underPressure: false);
        var hot = EcoQosPlanner.Plan(processes, 0, Array.Empty<int>(), ProcessRuleSet.Default, underPressure: true);

        Assert.Equal(new[] { 200 }, calm.OrderBy(x => x).ToArray());
        Assert.Equal(new[] { 200, 300 }, hot.OrderBy(x => x).ToArray());
    }

    [Fact]
    public void PlannerBackground_OnlyCuratedProcesses()
    {
        var processes = new[]
        {
            new ProcessInfo(100, "chrome"),
            new ProcessInfo(200, "spotify"),
            new ProcessInfo(300, "consola-agente"),
            new ProcessInfo(400, "traycer")
        };

        var result = EcoQosPlanner.PlanBackground(processes, 0, Array.Empty<int>(), ProcessRuleSet.Default);

        // El modo de fondo baja también la prioridad de E/S: solo para el fondo curado.
        Assert.Equal(new[] { 200 }, result.ToArray());
    }

    [Fact]
    public void PlannerBackground_SkipsForegroundTree()
    {
        var processes = new[]
        {
            new ProcessInfo(200, "spotify"),
            new ProcessInfo(201, "onedrive"),
            new ProcessInfo(300, "notepad")
        };

        // notepad es el primer plano: ni él ni su árbol se tocan.
        var result = EcoQosPlanner.PlanBackground(processes, 300, new[] { 300 }, ProcessRuleSet.Default);

        Assert.Equal(new[] { 200, 201 }, result.OrderBy(x => x).ToArray());
    }
    [Fact]
    public void Planner_IgnoresSystemPids()
    {
        var processes = new[] { new ProcessInfo(4, "system"), new ProcessInfo(200, "spotify") };
        var curated = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "system", "spotify" };

        var result = EcoQosPlanner.Plan(processes, 0, Array.Empty<int>(), curated, new HashSet<string>());

        Assert.Equal(new[] { 200 }, result.ToArray());
    }
}