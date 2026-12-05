using Aura.Core;
using Aura.Core.Actuators;

namespace Aura.Core.Tests.Fakes;

public sealed class FakeClock : IClock
{
    public DateTimeOffset Now { get; set; } = new(2026, 12, 2, 10, 0, 0, TimeSpan.Zero);
    public void Advance(TimeSpan delta) => Now += delta;
}

public sealed class FakeSensor : ISensorSource
{
    public SensorSnapshot Snapshot { get; set; }
    public SensorSnapshot Read() => Snapshot;

    public static SensorSnapshot Make(
        bool ac = true,
        int brightness = 90,
        double foregroundCpu = 0,
        double totalCpu = 5,
        double? temperature = null,
        int battery = 80,
        TimeSpan? idle = null,
        bool active = true,
        int foregroundPid = 100,
        uint throttleReasons = 0,
        double? queueLength = null,
        double? dpcPercent = null)
        => new(
            ac ? PowerSource.Ac : PowerSource.Battery,
            battery,
            null,
            totalCpu,
            foregroundCpu,
            foregroundPid,
            active,
            idle ?? TimeSpan.Zero,
            brightness,
            temperature,
            throttleReasons,
            throttleReasons != 0,
            queueLength,
            dpcPercent);
}

public sealed class FakeActuator : IActuator
{
    public List<string> Calls { get; } = new();
    public List<int> BrightnessCalls { get; } = new();
    public int Brightness { get; set; } = 50;
    public Guid ActualOverlay { get; private set; } = OverlayGuids.Eco;

    public Task SetOverlayAsync(PowerProfile profile, CancellationToken ct) => SetOverlayGuidAsync(OverlayGuids.For(profile), ct);

    public Task SetOverlayGuidAsync(Guid overlayGuid, CancellationToken ct)
    {
        Calls.Add($"overlay:{overlayGuid}");
        ActualOverlay = overlayGuid;
        return Task.CompletedTask;
    }

    public Task SetBrightnessAsync(int percent, CancellationToken ct)
    {
        Calls.Add($"brightness:{percent}");
        BrightnessCalls.Add(percent);
        Brightness = percent;
        return Task.CompletedTask;
    }

    public Task<int?> GetBrightnessAsync(CancellationToken ct) => Task.FromResult<int?>(Brightness);

    public Task SetEcoQosAsync(int pid, bool enabled, CancellationToken ct)
    {
        Calls.Add($"ecoqos:{pid}:{(enabled ? "on" : "off")}");
        return Task.CompletedTask;
    }

    public Task<PowerProfile?> GetActualOverlayAsync(CancellationToken ct) => Task.FromResult(OverlayGuids.From(ActualOverlay));

    public Task<Guid?> GetActualOverlayGuidAsync(CancellationToken ct) => Task.FromResult<Guid?>(ActualOverlay);

    public void SetActualOverlay(Guid overlay) => ActualOverlay = overlay;
}

public sealed class FakeEcoCoordinator : IEcoQosCoordinator
{
    public int SyncCalls { get; private set; }
    public int ReleaseCalls { get; private set; }
    public bool? LastEnable { get; private set; }
    public bool? LastPressure { get; private set; }

    public Task SyncAsync(bool enable, int foregroundPid, bool underPressure, CancellationToken ct)
    {
        SyncCalls++;
        LastEnable = enable;
        LastPressure = underPressure;
        return Task.CompletedTask;
    }

    public Task ReleaseAllAsync(CancellationToken ct)
    {
        ReleaseCalls++;
        LastEnable = false;
        return Task.CompletedTask;
    }
}
public sealed class FakeForegroundBoost : IForegroundBoost
{
    public List<(int Pid, ForegroundBoostLevel Level)> Holds { get; } = new();
    public int Releases { get; private set; }

    public bool Hold(int pid, ForegroundBoostLevel level)
    {
        Holds.Add((pid, level));
        return true;
    }

    public bool Release()
    {
        Releases++;
        return true;
    }
}
