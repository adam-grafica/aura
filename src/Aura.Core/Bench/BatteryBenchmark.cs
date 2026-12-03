using Aura.Core.Interop;
using Aura.Core.Sensors;

namespace Aura.Core.Bench;

public sealed record BatteryMeasurement(
    double Watts,
    double EnergyWh,
    TimeSpan Duration,
    int Samples,
    double SlopeWatts,
    double SlopeStdError,
    double RSquared);

public sealed record RegressionFit(double Watts, double StdError, double RSquared);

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
    /// Ajusta una recta a la capacidad restante (Wh) frente al tiempo (min) y devuelve
    /// la potencia como pendiente. Es mas robusto que restar los extremos porque promedia
    /// todo el tramo y expone la calidad del ajuste (R2) y el error estandar de la pendiente.
    /// </summary>
    public static RegressionFit? FitPower(IReadOnlyList<(double Minutes, double Wh)> points)
    {
        var n = points.Count;
        if (n < 4) return null;

        var meanT = points.Average(p => p.Minutes);
        var meanW = points.Average(p => p.Wh);

        var sxx = 0.0;
        var sxy = 0.0;
        foreach (var (minutes, wh) in points)
        {
            var dt = minutes - meanT;
            sxx += dt * dt;
            sxy += dt * (wh - meanW);
        }

        if (sxx <= 1e-9) return null;

        var slope = sxy / sxx;          // Wh por minuto (negativo al descargar)
        var intercept = meanW - slope * meanT;

        var sse = 0.0;
        var sst = 0.0;
        foreach (var (minutes, wh) in points)
        {
            var predicted = intercept + slope * minutes;
            sse += (wh - predicted) * (wh - predicted);
            sst += (wh - meanW) * (wh - meanW);
        }

        var watts = -slope * 60.0;
        var variance = n > 2 ? sse / (n - 2) : 0.0;
        var stdErrorSlope = Math.Sqrt(variance / sxx);
        var stdErrorWatts = stdErrorSlope * 60.0;
        var r2 = sst > 1e-12 ? 1.0 - sse / sst : 1.0;

        return new RegressionFit(watts, stdErrorWatts, r2);
    }

    /// <summary>
    /// Mide energia integrando la capacidad restante del paquete (mWh) y ajusta una recta.
    /// Mantiene el sistema despierto y puede anadir una carga sintetica fija.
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
        var points = new List<(double Minutes, double Wh)> { (0.0, start.Value / 1000.0) };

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
                var minutes = (DateTimeOffset.Now - startedAt).TotalMinutes;
                points.Add((minutes, sample / 1000.0));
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

        var fit = FitPower(points);
        return new BatteryMeasurement(
            watts.Value,
            energyWh,
            elapsed,
            points.Count,
            fit?.Watts ?? watts.Value,
            fit?.StdError ?? 0,
            fit?.RSquared ?? 0);
    }
}