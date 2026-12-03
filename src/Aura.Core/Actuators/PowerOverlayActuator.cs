using Aura.Core.Interop;

namespace Aura.Core.Actuators;

/// <summary>Cambia el modo de energía de Windows mediante la API documentada de overlays.</summary>
public sealed class PowerOverlayActuator
{
    public void Set(PowerProfile profile) => SetGuid(OverlayGuids.For(profile));

    public void SetGuid(Guid overlayGuid)
    {
        var guid = overlayGuid;
        var rc = NativeMethods.PowerSetActiveOverlayScheme(ref guid);
        if (rc != 0)
            throw new InvalidOperationException($"PowerSetActiveOverlayScheme falló con código {rc}.");
    }

    public Guid? GetActual()
    {
        var rc = NativeMethods.PowerGetActualOverlayScheme(out var guid);
        return rc == 0 ? guid : null;
    }

    public Guid? GetEffective()
    {
        var rc = NativeMethods.PowerGetEffectiveOverlayScheme(out var guid);
        return rc == 0 ? guid : null;
    }
}