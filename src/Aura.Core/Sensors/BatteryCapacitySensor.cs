using System.Runtime.InteropServices;
using Aura.Core.Interop;

namespace Aura.Core.Sensors;

/// <summary>Capacidad restante del paquete en mWh. Es la fuente fiable para integrar energía.</summary>
public sealed class BatteryCapacitySensor
{
    public int? ReadFullChargeCapacityMwh()
    {
        var state = ReadState();
        if (state is null || state.Value.FullChargeCapacity == 0) return null;
        return (int)state.Value.FullChargeCapacity;
    }

    public int? ReadRemainingCapacityMwh()
    {
        var state = ReadState();
        if (state is null) return null;
        var capacity = (int)state.Value.RemainingCapacity;
        return capacity > 0 ? capacity : null;
    }

    private static SYSTEM_BATTERY_STATE? ReadState()
    {
        var size = Marshal.SizeOf<SYSTEM_BATTERY_STATE>();
        var buffer = Marshal.AllocHGlobal(size);

        try
        {
            var rc = NativeMethods.CallNtPowerInformation(
                NativeMethods.SystemBatteryState, IntPtr.Zero, 0, buffer, (uint)size);
            if (rc != 0) return null;

            var state = Marshal.PtrToStructure<SYSTEM_BATTERY_STATE>(buffer);
            return state.BatteryPresent == 0 ? null : state;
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