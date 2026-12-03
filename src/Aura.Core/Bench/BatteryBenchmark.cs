namespace Aura.Core.Bench;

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

    public static async Task<double?> SampleAverageWattsAsync(
        ISensorSource sensors,
        TimeSpan duration,
        TimeSpan interval,
        CancellationToken ct)
    {
        var samples = new List<int>();
        var deadline = DateTimeOffset.Now + duration;

        while (DateTimeOffset.Now < deadline)
        {
            ct.ThrowIfCancellationRequested();
            var snapshot = sensors.Read();
            if (snapshot.DischargeRateMw is int rate) samples.Add(rate);
            await Task.Delay(interval, ct).ConfigureAwait(false);
        }

        return AverageWatts(samples);
    }
}