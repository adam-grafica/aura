using System.Runtime.InteropServices;
using Aura.Core.Interop;

namespace Aura.Core.Sensors;

/// <summary>
/// Lee el motivo de limitacion del procesador desde la zona termica ACPI vía PDH.
/// En este Latitude 5400 <c>MSAcpi_ThermalZoneTemperature</c> no expone ninguna instancia, pero
/// el contador <c>Throttle Reasons</c> si existe y es la senal que usa Windows para decidir.
/// Devuelve null si el equipo no lo publica; en ese caso el gobernador sigue con la temperatura.
/// </summary>
public sealed class ThrottleSensor
{
    private const string WildcardPath = @"\Thermal Zone Information(*)\Throttle Reasons";
    private static readonly TimeSpan CacheFor = TimeSpan.FromSeconds(10);
    private static readonly TimeSpan CollectGap = TimeSpan.FromMilliseconds(600);

    private readonly object _gate = new();
    private IntPtr _query;
    private IntPtr _counter;
    private bool _unavailable;
    private bool _hasBaseline;
    private uint? _cached;
    private DateTimeOffset _cachedAt = DateTimeOffset.MinValue;

    public uint? ReadThrottleReasons()
    {
        lock (_gate)
        {
            if (_cachedAt != DateTimeOffset.MinValue && DateTimeOffset.Now - _cachedAt < CacheFor) return _cached;
            _cachedAt = DateTimeOffset.Now;
            _cached = TryRead();
            return _cached;
        }
    }

    private uint? TryRead()
    {
        if (_unavailable) return null;

        try
        {
            if (_query == IntPtr.Zero && !Open())
            {
                _unavailable = true;
                return null;
            }

            // PDH necesita dos recolecciones separadas para entregar un valor valido.
            if (!_hasBaseline)
            {
                NativeMethods.PdhCollectQueryData(_query);
                Thread.Sleep((int)CollectGap.TotalMilliseconds);
                _hasBaseline = true;
            }

            if (NativeMethods.PdhCollectQueryData(_query) != 0) return null;

            var rc = NativeMethods.PdhGetFormattedCounterValue(
                _counter, NativeMethods.PdhFmtDouble, IntPtr.Zero, out var value);
            if (rc != 0) return null;

            return value.DoubleValue <= 0 ? 0u : (uint)value.DoubleValue;
        }
        catch
        {
            return null;
        }
    }

    private bool Open()
    {
        if (NativeMethods.PdhOpenQuery(null, UIntPtr.Zero, out _query) != 0) return false;

        var path = ResolvePath();
        if (path is null) return false;

        return NativeMethods.PdhAddEnglishCounter(_query, path, UIntPtr.Zero, out _counter) == 0;
    }

    private static string? ResolvePath()
    {
        uint length = 0;
        NativeMethods.PdhExpandWildCardPath(null, WildcardPath, IntPtr.Zero, ref length, 0);
        if (length == 0) return null;

        var buffer = Marshal.AllocHGlobal((int)length * 2);
        try
        {
            if (NativeMethods.PdhExpandWildCardPath(null, WildcardPath, buffer, ref length, 0) != 0) return null;
            var expanded = Marshal.PtrToStringUni(buffer);
            if (string.IsNullOrWhiteSpace(expanded)) return null;
            return expanded.Split('\0')[0];
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }
}
