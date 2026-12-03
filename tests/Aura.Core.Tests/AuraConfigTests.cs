using Aura.Core;

namespace Aura.Core.Tests;

public class AuraConfigTests
{
    [Fact]
    public void Defaults_MatchSpec()
    {
        var c = new AuraConfig();
        Assert.Equal(90, c.AcBrightness);
        Assert.Equal(55, c.DcBrightness);
        Assert.Equal(TimeSpan.FromMinutes(20), c.HibernateAfter);
        Assert.Equal(20, c.DemandEnterForegroundCpuPercent);
        Assert.Equal(TimeSpan.FromSeconds(2), c.DemandEnterAfter);
        Assert.Equal(TimeSpan.FromSeconds(20), c.DemandReleaseAfter);
    }

    [Theory]
    [InlineData(-1)]
    [InlineData(101)]
    public void Brightness_OutOfRange_Throws(int value)
    {
        var c = new AuraConfig { DcBrightness = value };
        Assert.Throws<ArgumentOutOfRangeException>(() => c.Validate());
    }

    [Fact]
    public void ThermalThresholds_MustBeOrdered()
    {
        var c = new AuraConfig { ThermalThrottleC = 80, ThermalRecoverC = 90 };
        Assert.Throws<ArgumentException>(() => c.Validate());
    }

    [Fact]
    public void CriticalBattery_MustBeBelowEco()
    {
        var c = new AuraConfig { BatteryCriticalPercent = 30, BatteryEcoPercent = 25 };
        Assert.Throws<ArgumentException>(() => c.Validate());
    }
}