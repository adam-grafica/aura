using System.Runtime.InteropServices;
using Aura.Core.Interop;

namespace Aura.Core.Sensors;

/// <summary>Capacidad restante del paquete en mWh. Es la fuente fiable para integrar energía.</summary>
public sealed class BatteryCapacitySensor
{
    public int? ReadRemainingCapacityMwh()
    {
        var size = Marshal.SizeOf<SYSTEM_BATTERY_STATE>();
        var buffer = Marshal.AllocHGlobal(size);

        try
        {
            var rc = NativeMethods.CallNtPowerInformation(
                NativeMethods.SystemBatteryState, IntPtr.Zero, 0, buffer, (uint)size);
            if (rc != 0) return null;

            var state = Marshal.PtrToStructure<SYSTEM_BATTERY_STATE>(buffer);
            if (state.BatteryPresent == 0) return null;
            var capacity = (int)state.RemainingCapacity;
            return capacity > 0 ? capacity : null;
        }
        catch
        {
            return null;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }
}