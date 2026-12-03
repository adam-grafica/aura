using System.Management;

namespace Aura.Core.Sensors;

public sealed record ProcessLoad(string Name, double CpuPercent, double IoBytesPerSec, long WorkingSetBytes);

/// <summary>
/// Atribucion de carga por proceso usando las clases de rendimiento de WMI, que no dependen
/// del idioma del sistema (los contadores PDH en ingles no resuelven en este Windows).
/// <see cref="ProcessLoad.CpuPercent"/> ya viene normalizado al total de la maquina.
/// </summary>
public sealed class BackgroundLoadSensor
{
    private static readonly string[] Ignored = { "_Total", "Idle" };

    public IReadOnlyList<ProcessLoad> Read()
    {
        var cores = Math.Max(1, Environment.ProcessorCount);
        var list = new List<ProcessLoad>();

        try
        {
            using var searcher = new ManagementObjectSearcher(
                "root/CIMV2",
                "SELECT Name, PercentProcessorTime, IODataBytesPersec, WorkingSet FROM Win32_PerfFormattedData_PerfProc_Process");

            foreach (ManagementObject item in searcher.Get())
            {
                using (item)
                {
                    if (item["Name"] is not string raw || Ignored.Contains(raw)) continue;

                    // WMI reporta instancias duplicadas como "chrome#3"; el nombre base es el proceso.
                    var name = raw.Split('#')[0];
                    list.Add(new ProcessLoad(
                        name,
                        ToDouble(item["PercentProcessorTime"]) / cores,
                        ToDouble(item["IODataBytesPersec"]),
                        (long)ToDouble(item["WorkingSet"])));
                }
            }
        }
        catch
        {
            // Sin proveedor de rendimiento: se devuelve lo que se haya podido leer.
        }

        return list;
    }

    public double ReadProcessorQueueLength()
    {
        try
        {
            using var searcher = new ManagementObjectSearcher(
                "root/CIMV2",
                "SELECT ProcessorQueueLength FROM Win32_PerfFormattedData_PerfOS_System");

            foreach (ManagementObject item in searcher.Get())
            {
                using (item) return ToDouble(item["ProcessorQueueLength"]);
            }
        }
        catch
        {
            // Sin dato: la cola desconocida no debe romper la medicion.
        }

        return 0;
    }

    private static double ToDouble(object? value)
    {
        if (value is null) return 0;
        try
        {
            return Convert.ToDouble(value);
        }
        catch
        {
            return 0;
        }
    }
}

public static class LoadAggregator
{
    /// <summary>Promedia varias muestras por nombre de proceso y ordena por CPU descendente.</summary>
    public static IReadOnlyList<ProcessLoad> Aggregate(IEnumerable<IReadOnlyList<ProcessLoad>> samples)
    {
        var usable = samples.Where(sample => sample.Count > 0).ToList();
        if (usable.Count == 0) return Array.Empty<ProcessLoad>();

        return usable
            .SelectMany(sample => sample)
            .GroupBy(load => load.Name, StringComparer.OrdinalIgnoreCase)
            .Select(group => new ProcessLoad(
                group.Key,
                Math.Round(group.Average(load => load.CpuPercent), 2),
                group.Average(load => load.IoBytesPerSec),
                group.Max(load => load.WorkingSetBytes)))
            .OrderByDescending(load => load.CpuPercent)
            .ToArray();
    }
}