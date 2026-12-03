using Aura.Core.Interop;
using Aura.Core.Sensors;

namespace Aura.Core.Bench;

public sealed record BatteryMeasurement(double Watts, double EnergyWh, TimeSpan Duration, int Samples);

public static class BatteryBenchmark
{
    public const double DesignCapacityWh = 50.99;

    public static double? AverageWatts(IReadOnlyList<int> dischargeSamplesMw)
    {
        var valid = dischargeSamplesMw.Where(value => value > 0).ToArray();
        return valid.Length == 0 ? null : valid.Average() / 1000.0;
    }

    public static double? ProjectHours(double? watts, double capacityWh = DesignCapacityWh)
    {
        if (watts is not > 0 || capacityWh <= 0) return null;
        return capacityWh / watts.Value;
    }

    public static double? WattsFromEnergy(double energyWh, TimeSpan duration)
    {
        if (energyWh <= 0 || duration <= TimeSpan.Zero) return null;
        return energyWh / duration.TotalHours;
    }

    /// <summary>
    /// Mide energía real integrando la capacidad restante del paquete (mWh) durante la ventana.
    /// Mantiene el sistema despierto y puede añadir una carga sintética fija.
    /// </summary>
    public static async Task<BatteryMeasurement?> MeasureAsync(
        TimeSpan duration,
        TimeSpan interval,
        double loadPercentOfOneCore,
        CancellationToken ct)
    {
        var capacity = new BatteryCapacitySensor();
        var start = capacity.ReadRemainingCapacityMwh();
        if (start is null) return null;

        var startedAt = DateTimeOffset.Now;
        var samples = 1;
        var minimum = start.Value;
        var maximum = start.Value;

        NativeMethods.SetThreadExecutionState(
            NativeMethods.EsContinuous | NativeMethods.EsSystemRequired | NativeMethods.EsDisplayRequired);

        using var load = new FixedCpuLoad(loadPercentOfOneCore);

        try
        {
            var deadline = startedAt + duration;
            while (DateTimeOffset.Now < deadline)
            {
                ct.ThrowIfCancellationRequested();
                await Task.Delay(interval, ct).ConfigureAwait(false);

                if (capacity.ReadRemainingCapacityMwh() is not int sample) continue;
                samples++;
                minimum = Math.Min(minimum, sample);
                maximum = Math.Max(maximum, sample);
            }
        }
        finally
        {
            NativeMethods.SetThreadExecutionState(NativeMethods.EsContinuous);
        }

        var elapsed = DateTimeOffset.Now - startedAt;
        var end = capacity.ReadRemainingCapacityMwh();
        if (end is null) return null;

        var energyWh = (start.Value - end.Value) / 1000.0;
        var watts = WattsFromEnergy(energyWh, elapsed);
        if (watts is null) return null;

        return new BatteryMeasurement(watts.Value, energyWh, elapsed, samples);
    }
}