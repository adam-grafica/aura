namespace Aura.Core.Actuators;

/// <summary>Actuador de pruebas: registra lo que haría y no toca el sistema.</summary>
public sealed class DryRunActuator : IActuator
{
    private readonly List<string> _calls = new();
    private Guid _actualOverlay = OverlayGuids.Eco;
    private int _brightness = 50;

    public IReadOnlyList<string> Calls => _calls;

    public Task SetOverlayAsync(PowerProfile profile, CancellationToken ct) => SetOverlayGuidAsync(OverlayGuids.For(profile), ct);

    public Task SetOverlayGuidAsync(Guid overlayGuid, CancellationToken ct)
    {
        _calls.Add($"overlay:{overlayGuid}");
        _actualOverlay = overlayGuid;
        return Task.CompletedTask;
    }

    public Task SetBrightnessAsync(int percent, CancellationToken ct)
    {
        _calls.Add($"brightness:{percent}");
        _brightness = percent;
        return Task.CompletedTask;
    }

    public Task<int?> GetBrightnessAsync(CancellationToken ct) => Task.FromResult<int?>(_brightness);

    public Task SetEcoQosAsync(int pid, bool enabled, CancellationToken ct)
    {
        _calls.Add($"ecoqos:{pid}:{(enabled ? "on" : "off")}");
        return Task.CompletedTask;
    }

    public Task<PowerProfile?> GetActualOverlayAsync(CancellationToken ct) =>
        Task.FromResult(OverlayGuids.From(_actualOverlay));

    public Task<Guid?> GetActualOverlayGuidAsync(CancellationToken ct) => Task.FromResult<Guid?>(_actualOverlay);

    public void SetActualOverlay(Guid overlayGuid) => _actualOverlay = overlayGuid;
}