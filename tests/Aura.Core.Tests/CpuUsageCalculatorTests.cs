using Aura.Core.Sensors;

namespace Aura.Core.Tests;

public class CpuUsageCalculatorTests
{
    [Fact]
    public void FirstSample_ReturnsZero()
    {
        var calc = new CpuUsageCalculator();
        Assert.Equal(0, calc.AddSample(100, 200, 300));
    }

    [Fact]
    public void HalfBusy_ReturnsFiftyPercent()
    {
        var calc = new CpuUsageCalculator();
        calc.AddSample(0, 0, 0);
        // kernel incluye idle: 50 idle + 50 busy, user 0 => 100 total, 50 busy.
        Assert.Equal(50, calc.AddSample(50, 100, 0), 3);
    }

    [Fact]
    public void NoDelta_ReturnsZero()
    {
        var calc = new CpuUsageCalculator();
        calc.AddSample(10, 20, 30);
        Assert.Equal(0, calc.AddSample(10, 20, 30));
    }

    [Fact]
    public void ProcessPercent_ClampsAtHundred()
    {
        var p = CpuUsageCalculator.ProcessPercent(TimeSpan.Zero, TimeSpan.FromSeconds(10), TimeSpan.FromSeconds(1), 4);
        Assert.Equal(100, p, 3);
    }

    [Fact]
    public void ProcessPercent_ZeroElapsed_ReturnsZero()
    {
        Assert.Equal(0, CpuUsageCalculator.ProcessPercent(TimeSpan.Zero, TimeSpan.FromSeconds(1), TimeSpan.Zero, 4));
    }
}