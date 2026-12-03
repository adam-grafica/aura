using System.Runtime.InteropServices;
using Aura.Core.Interop;

namespace Aura.Core.Sensors;

/// <summary>
/// Lee el motivo de limitacion del procesador desde la zona termica ACPI vía PDH.
///
/// En este Latitude 5400 el proveedor termico esta degradado: <c>MSAcpi_ThermalZoneTemperature</c>
/// no expone ninguna instancia y abrir el contador <c>Throttle Reasons</c> cuesta ~12 s de media.
/// Por eso la lectura NUNCA se hace en linea: se refresca en segundo plano y el consumidor lee el
/// ultimo valor conocido. El gobernador prefiere no limitar (fail-open) antes que congelar el bucle.
/// </summary>
public sealed class ThrottleSensor
{
    private const string WildcardPath = @"\Thermal Zone Information(*)\Throttle Reasons";

    /// <summary>Una muestra cada cinco minutos: la limitacion termica de un 15 W dura minutos.</summary>
    private static readonly TimeSpan RefreshAfter = TimeSpan.FromMinutes(5);

    private readonly object _gate = new();
    private IntPtr _query;
    private IntPtr _counter;
    private bool _unavailable;
    private int _refreshing;
    private int _failures;
    private long _refreshedAtTicks = long.MinValue;
    private volatile int _latest = -1;

    /// <summary>Ultimo valor conocido. Null si aun no hay muestra o el equipo no lo publica.</summary>
    public uint? Current
    {
        get
        {
            var value = _latest;
            return value < 0 ? null : (uint)value;
        }
    }

    /// <summary>Dispara una lectura en segundo plano si la anterior ya caduco. Nunca bloquea.</summary>
    public void RefreshIfStale()
    {
        var ticks = Interlocked.Read(ref _refreshedAtTicks);
        if (_latest >= 0 && ticks != long.MinValue && DateTimeOffset.Now - new DateTimeOffset(ticks, TimeSpan.Zero) < RefreshAfter) return;
        if (Interlocked.Exchange(ref _refreshing, 1) != 0) return;

        Task.Run(() =>
        {
            try
            {
                var value = TryRead();

                // El sello se actualiza tambien cuando falla: sin esto, un sensor roto se
                // reintentaria en cada tick y cada intento cuesta ~12 s en este equipo.
                Interlocked.Exchange(ref _refreshedAtTicks, DateTimeOffset.Now.UtcTicks);

                if (value is not null)
                {
                    _failures = 0;
                    _latest = (int)value.Value;
                }
                else if (++_failures >= 3)
                {
                    _unavailable = true;
                }
            }
            finally
            {
                Interlocked.Exchange(ref _refreshing, 0);
            }
        });
    }

    private uint? TryRead()
    {
        lock (_gate)
        {
            if (_unavailable) return null;

            try
            {
                if (_query == IntPtr.Zero && !Open())
                {
                    _unavailable = true;
                    return null;
                }

                // PDH exige separar las recolecciones cuando el contador es de tipo tasa. En este
                // contador el valor ya es un entero acumulado, asi que una recoleccion basta.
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

            // La expansion devuelve una lista de rutas separadas por NUL: nos quedamos con la primera
            // (en este equipo solo existe una zona termica).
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