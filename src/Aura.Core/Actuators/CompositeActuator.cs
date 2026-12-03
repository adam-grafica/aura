namespace Aura.Core.Actuators;

public sealed class CompositeActuator : IActuator
{
    private readonly PowerOverlayActuator _overlay;
    private readonly BrightnessActuator _brightness;
    private readonly EcoQosActuator _ecoQos;

    public CompositeActuator(PowerOverlayActuator overlay, BrightnessActuator brightness, EcoQosActuator ecoQos)
    {
        _overlay = overlay;
        _brightness = brightness;
        _ecoQos = ecoQos;
    }

    public Task SetOverlayAsync(PowerProfile profile, CancellationToken ct)
    {
        _overlay.Set(profile);
        return Task.CompletedTask;
    }

    public Task SetOverlayGuidAsync(Guid overlayGuid, CancellationToken ct)
    {
        _overlay.SetGuid(overlayGuid);
        return Task.CompletedTask;
    }

    public Task SetBrightnessAsync(int percent, CancellationToken ct)
    {
        if (!_brightness.TrySet(percent))
            throw new InvalidOperationException("No se pudo ajustar el brillo del panel interno.");
        return Task.CompletedTask;
    }

    public Task<int?> GetBrightnessAsync(CancellationToken ct) => Task.FromResult(_brightness.Read());

    public Task SetEcoQosAsync(int pid, bool enabled, CancellationToken ct)
    {
        _ecoQos.TrySet(pid, enabled);
        return Task.CompletedTask;
    }

    public Task<PowerProfile?> GetActualOverlayAsync(CancellationToken ct) =>
        Task.FromResult(OverlayGuids.From(_overlay.GetActual() ?? Guid.Empty));

    public Task<Guid?> GetActualOverlayGuidAsync(CancellationToken ct) => Task.FromResult(_overlay.GetActual());
}