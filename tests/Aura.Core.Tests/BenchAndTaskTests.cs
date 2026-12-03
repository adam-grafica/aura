using Aura.Core.Bench;
using Aura.Core.Setup;

namespace Aura.Core.Tests;

public class BenchAndTaskTests
{
    [Fact]
    public void Report_ComputesDeltaPercent()
    {
        Assert.Equal(20, BenchReport.Delta(100, 120));
        Assert.Equal(-10, BenchReport.Delta(100, 90));
        Assert.Null(BenchReport.Delta(null, 90));
        Assert.Null(BenchReport.Delta(100, null));
        Assert.Null(BenchReport.Delta(0, 90));
    }

    [Fact]
    public void Battery_ProjectsHours()
    {
        Assert.Equal(2, BatteryBenchmark.ProjectHours(25, 50));
        Assert.Null(BatteryBenchmark.ProjectHours(0));
        Assert.Null(BatteryBenchmark.ProjectHours(null));
    }

    [Fact]
    public void Battery_AverageWatts_IgnoresInvalidSamples()
    {
        Assert.Equal(10, BatteryBenchmark.AverageWatts(new[] { 10_000, 10_000, 0, -5 }));
        Assert.Null(BatteryBenchmark.AverageWatts(Array.Empty<int>()));
    }

    [Fact]
    public void Battery_WattsFromEnergy()
    {
        Assert.Equal(12, BatteryBenchmark.WattsFromEnergy(3, TimeSpan.FromMinutes(15)));
        Assert.Null(BatteryBenchmark.WattsFromEnergy(0, TimeSpan.FromMinutes(15)));
        Assert.Null(BatteryBenchmark.WattsFromEnergy(3, TimeSpan.Zero));
    }

    [Fact]
    public void FitPower_RecoversKnownSlope()
    {
        // 12 W durante 10 min => consume 2 Wh: la recta debe dar -0,2 Wh/min.
        var points = Enumerable.Range(0, 11)
            .Select(i => ((double)i, 5.0 - 0.2 * i))
            .ToArray();

        var fit = BatteryBenchmark.FitPower(points);

        Assert.NotNull(fit);
        Assert.Equal(12.0, fit!.Watts, 3);
        Assert.True(fit.RSquared > 0.999);
        Assert.True(fit.StdError < 0.01);
    }

    [Fact]
    public void FitPower_RejectsTooFewPoints()
    {
        Assert.Null(BatteryBenchmark.FitPower(new[] { (0.0, 5.0), (1.0, 4.9), (2.0, 4.8) }));
    }

    [Fact]
    public void CpuBenchmark_ReturnsPositiveThroughput()
    {
        Assert.True(CpuBenchmark.HashThroughputMbps(megabytes: 4, threads: 1) > 0);
        Assert.True(CpuBenchmark.HashThroughputMbps(megabytes: 4, threads: 2) > 0);
    }

    [Fact]
    public void TaskXml_HasLogonTrigger()
    {
        var xml = ScheduledTask.BuildXml(@"C:\Program Files\Aura\Aura.exe");
        Assert.Contains("<LogonTrigger>", xml);
        Assert.Contains("Aura.exe", xml);
    }

    [Fact]
    public void TaskXml_RunsHighest()
    {
        var xml = ScheduledTask.BuildXml(@"C:\Program Files\Aura\Aura.exe");
        Assert.Contains("<RunLevel>HighestAvailable</RunLevel>", xml);
    }

    [Fact]
    public void TaskXml_RestartsOnFailure()
    {
        var xml = ScheduledTask.BuildXml(@"C:\Program Files\Aura\Aura.exe");
        Assert.Contains("<RestartOnFailure>", xml);
        Assert.Contains("<Count>3</Count>", xml);
    }

    [Fact]
    public void TaskXml_IsWellFormed()
    {
        var xml = ScheduledTask.BuildXml(@"C:\Program Files\Aura\Aura.exe");
        var document = System.Xml.Linq.XDocument.Parse(xml);
        Assert.NotNull(document.Root);
    }
}