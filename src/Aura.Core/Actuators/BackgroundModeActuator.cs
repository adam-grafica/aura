using Aura.Core.Interop;

namespace Aura.Core.Actuators;

/// <summary>
/// Modo de fondo de Windows para la lista curada: baja la clase de prioridad, la prioridad de
/// memoria y la de E/S del proceso. Es <c>PROCESS_MODE_BACKGROUND_BEGIN</c>, documentado y
/// reversible con <c>PROCESS_MODE_BACKGROUND_END</c>.
///
/// Se aplica solo a procesos cuyo trabajo es de fondo (sincronizadores, actualizadores, indexador),
/// nunca al primer plano ni a la lista de exclusion.
/// </summary>
public sealed class BackgroundModeActuator : IBackgroundModeActuator
{
    public bool TrySet(int pid, bool enabled)
    {
        if (pid <= 4) return false;

        var handle = NativeMethods.OpenProcess(NativeMethods.ProcessSetInformation, false, (uint)pid);
        if (handle == IntPtr.Zero) return false;

        try
        {
            return NativeMethods.SetPriorityClass(
                handle,
                enabled ? NativeMethods.ProcessModeBackgroundBegin : NativeMethods.ProcessModeBackgroundEnd);
        }
        finally
        {
            NativeMethods.CloseHandle(handle);
        }
    }
}