using Aura.Core;
using Aura.Core.Actuators;
using Aura.Core.Persistence;
using Aura.Core.Power;
using Aura.Core.Tests.Fakes;

namespace Aura.Core.Tests;

public sealed class FakePowerPlanService : IPowerPlanService
{
    public Guid Active { get; set; } = PowerSettingIds.BalancedScheme;
    public Dictionary<Guid, string> Schemes { get; } = new() { [PowerSettingIds.BalancedScheme] = "Equilibrado" };
    public Dictionary<(Guid, Guid, Guid), uint> DcValues { get; } = new();
    public List<string> Calls { get; } = new();

    public Guid GetActiveScheme() => Active;

    public Task<IReadOnlyDictionary<Guid, string>> ListAsync(CancellationToken ct) =>
        Task.FromResult<IReadOnlyDictionary<Guid, string>>(Schemes);

    public Task<bool> ExistsAsync(Guid scheme, CancellationToken ct) => Task.FromResult(Schemes.ContainsKey(scheme));

    public Task<Guid> EnsureAuraPlanAsync(CancellationToken ct)
    {
        var guid = Guid.NewGuid();
        Schemes[guid] = PowerPlanService.AuraPlanName;
        return Task.FromResult(guid);
    }

    public Task ActivateAsync(Guid scheme, CancellationToken ct)
    {
        Calls.Add($"activate:{scheme}");
        Active = scheme;
        return Task.CompletedTask;
    }

    public Task DeleteAsync(Guid scheme, CancellationToken ct)
    {
        Calls.Add($"delete:{scheme}");
        Schemes.Remove(scheme);
        return Task.CompletedTask;
    }

    public Task ApplyStaticValuesAsync(Guid scheme, AuraConfig config, CancellationToken ct)
    {
        Calls.Add($"apply:{scheme}");
        return Task.CompletedTask;
    }

    public uint ReadAcValue(Guid scheme, Guid subGroup, Guid setting) => 0;

    public uint ReadDcValue(Guid scheme, Guid subGroup, Guid setting) =>
        DcValues.TryGetValue((scheme, subGroup, setting), out var value) ? value : 600;

    public bool WriteAcValue(Guid scheme, Guid subGroup, Guid setting, uint value) => true;

    public bool WriteDcValue(Guid scheme, Guid subGroup, Guid setting, uint value)
    {
        DcValues[(scheme, subGroup, setting)] = value;
        return true;
    }
}

public sealed class InMemorySnapshotStore : ISnapshotStore
{
    public AuraSnapshot? Snapshot { get; private set; }

    public Task SaveAsync(AuraSnapshot snapshot, CancellationToken ct)
    {
        Snapshot = snapshot;
        return Task.CompletedTask;
    }

    public Task<AuraSnapshot?> LoadAsync(CancellationToken ct) => Task.FromResult(Snapshot);

    public Task DeleteAsync(CancellationToken ct)
    {
        Snapshot = null;
        return Task.CompletedTask;
    }
}

public class SnapshotTests
{
    [Fact]
    public async Task Capture_ThenRestore_ReactivatesOriginalPlan()
    {
        var plans = new FakePowerPlanService();
        var actuator = new FakeActuator { Brightness = 80 };
        var store = new InMemorySnapshotStore();
        var service = new SnapshotService(plans, actuator, store, new NullJournal(), new FakeClock());

        var snapshot = await service.CaptureAsync(default);
        var aura = await plans.EnsureAuraPlanAsync(default);
        await service.AttachAuraPlanAsync(snapshot, aura, default);

        plans.Active = aura;
        await service.RestoreAsync(default);

        Assert.Equal(PowerSettingIds.BalancedScheme, plans.Active);
        Assert.False(plans.Schemes.ContainsKey(aura));
    }

    [Fact]
    public async Task Restore_WhenOriginalMissing_ActivatesBalancedAndKeepsSnapshot()
    {
        var plans = new FakePowerPlanService();
        var missing = Guid.NewGuid();
        var actuator = new FakeActuator { Brightness = 55 };
        var store = new InMemorySnapshotStore();
        var service = new SnapshotService(plans, actuator, store, new NullJournal(), new FakeClock());

        await store.SaveAsync(new AuraSnapshot(missing, null, null, 80, 55, 0, 600, 300, DateTimeOffset.Now), default);
        await service.RestoreAsync(default);

        Assert.Equal(PowerSettingIds.BalancedScheme, plans.Active);
        Assert.NotNull(await store.LoadAsync(default));
    }

    [Fact]
    public async Task Capture_ThenRestore_RestoresAdaptiveBrightness()
    {
        var plans = new FakePowerPlanService();
        var actuator = new FakeActuator { Brightness = 100 };
        var store = new InMemorySnapshotStore();
        var service = new SnapshotService(plans, actuator, store, new NullJournal(), new FakeClock());

        var key = (PowerSettingIds.BalancedScheme, PowerSettingIds.SubVideo, PowerSettingIds.AdaptiveBrightness);
        plans.DcValues[key] = 1;

        var snapshot = await service.CaptureAsync(default);
        Assert.Equal(1u, snapshot.AdaptiveBrightnessDc);

        plans.DcValues[key] = 0;
        await service.RestoreAsync(default);

        Assert.Equal(1u, plans.DcValues[key]);
    }

    [Fact]
    public async Task Restore_DoesNotOverwriteManualBrightness()
    {
        var plans = new FakePowerPlanService();
        var actuator = new FakeActuator { Brightness = 70 };
        var store = new InMemorySnapshotStore();
        var service = new SnapshotService(plans, actuator, store, new NullJournal(), new FakeClock());

        await store.SaveAsync(new AuraSnapshot(PowerSettingIds.BalancedScheme, null, null, 80, 55, 0, 600, 300, DateTimeOffset.Now), default);
        await service.RestoreAsync(default);

        Assert.DoesNotContain(actuator.Calls, call => call == "brightness:80");
    }

    [Fact]
    public async Task Restore_RestoresBrightness_WhenUnchanged()
    {
        var plans = new FakePowerPlanService();
        var actuator = new FakeActuator { Brightness = 55 };
        var store = new InMemorySnapshotStore();
        var service = new SnapshotService(plans, actuator, store, new NullJournal(), new FakeClock());

        await store.SaveAsync(new AuraSnapshot(PowerSettingIds.BalancedScheme, null, null, 80, 55, 0, 600, 300, DateTimeOffset.Now), default);
        await service.RestoreAsync(default);

        Assert.Contains("brightness:80", actuator.Calls);
    }
}