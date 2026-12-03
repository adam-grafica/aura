using System.Runtime.InteropServices;
using Aura.Core.Interop;

namespace Aura.Core.Actuators;

/// <summary>Aplica EcoQoS (velocidad de ejecución reducida) a un proceso concreto.</summary>
public sealed class EcoQosActuator
{
    public bool TrySet(int pid, bool enabled)
    {
        if (pid <= 4) return false;

        var handle = NativeMethods.OpenProcess(NativeMethods.ProcessSetInformation, false, (uint)pid);
        if (handle == IntPtr.Zero) return false;

        try
        {
            var state = new PROCESS_POWER_THROTTLING_STATE
            {
                Version = 1,
                ControlMask = NativeMethods.PowerThrottlingExecutionSpeed,
                StateMask = enabled ? NativeMethods.PowerThrottlingExecutionSpeed : 0
            };

            return NativeMethods.SetProcessInformation(
                handle,
                NativeMethods.ProcessPowerThrottling,
                ref state,
                (uint)Marshal.SizeOf<PROCESS_POWER_THROTTLING_STATE>());
        }
        finally
        {
            NativeMethods.CloseHandle(handle);
        }
    }
}