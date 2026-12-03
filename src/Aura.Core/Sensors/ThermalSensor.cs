using System.Management;

namespace Aura.Core.Sensors;

/// <summary>Lectura best-effort de la zona térmica ACPI. Devuelve null si el equipo no la expone.</summary>
public sealed class ThermalSensor
{
    public double? ReadCelsius()
    {
        try
        {
            using var searcher = new ManagementObjectSearcher("root/WMI", "SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature");
            foreach (ManagementObject item in searcher.Get())
            {
                using (item)
                {
                    var raw = item["CurrentTemperature"];
                    if (raw is null) continue;
                    var tenthsKelvin = Convert.ToDouble(raw);
                    var celsius = tenthsKelvin / 10.0 - 273.15;
                    if (celsius is > -20 and < 150) return celsius;
                }
            }
        }
        catch
        {
            // Sin sensor ACPI utilizable.
        }

        return null;
    }
}