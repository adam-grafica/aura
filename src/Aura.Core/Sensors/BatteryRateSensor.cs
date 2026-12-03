using System.Management;

namespace Aura.Core.Sensors;

/// <summary>Tasa de descarga real del driver ACPI vía WMI, con caché corta.</summary>
public sealed class BatteryRateSensor
{
    private static readonly TimeSpan CacheFor = TimeSpan.FromSeconds(5);

    private readonly object _gate = new();
    private int? _cached;
    private DateTimeOffset _cachedAt = DateTimeOffset.MinValue;

    public int? ReadDischargeRateMw()
    {
        lock (_gate)
        {
            if (_cached is not null && DateTimeOffset.Now - _cachedAt < CacheFor) return _cached;

            _cachedAt = DateTimeOffset.Now;
            _cached = TryRead();
            return _cached;
        }
    }

    private static int? TryRead()
    {
        try
        {
            using var searcher = new ManagementObjectSearcher(
                "root/WMI", "SELECT DischargeRate, Discharging FROM BatteryStatus");

            foreach (ManagementObject instance in searcher.Get())
            {
                using (instance)
                {
                    if (!Convert.ToBoolean(instance["Discharging"])) continue;
                    var raw = instance["DischargeRate"];
                    if (raw is null) continue;
                    var value = Convert.ToInt32(raw);
                    if (value > 0) return value;
                }
            }
        }
        catch
        {
            // Sin WMI: se usará el valor de CallNtPowerInformation como respaldo.
        }

        return null;
    }
}