namespace Aura.Core.Bench;

public sealed record BenchReport(
    string Label,
    DateTimeOffset CreatedAt,
    double? CpuMultiMbps,
    double? CpuSingleMbps,
    double? DiskWriteMbps,
    double? DiskReadMbps,
    double? BatteryWatts,
    double? ProjectedHours,
    int? BrightnessPercent = null,
    double? BatteryEnergyWh = null,
    double? BatterySlopeWatts = null,
    double? BatteryWattsStdError = null,
    double? BatteryRSquared = null)
{
    public static double? Delta(double? before, double? after)
    {
        if (before is not > 0 || after is null) return null;
        return (after.Value - before.Value) / before.Value * 100.0;
    }
}