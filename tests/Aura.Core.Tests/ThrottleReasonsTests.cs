using Aura.Core.Sensors;

namespace Aura.Core.Tests;

public sealed class ThrottleReasonsTests
{
    [Fact]
    public void Zero_MeansNoThrottling() => Assert.Equal("ninguno", ThrottleReasons.Describe(0));

    [Fact]
    public void Thermal_AndProchot_AreDegrading()
    {
        Assert.True(ThrottleReasons.IsThermal(ThrottleReasons.Thermal));
        Assert.True(ThrottleReasons.IsThermal(ThrottleReasons.Prochot));
        Assert.False(ThrottleReasons.IsThermal(ThrottleReasons.PowerLimit));
    }

    [Fact]
    public void Describe_DecodesCombinedBits()
    {
        var text = ThrottleReasons.Describe(ThrottleReasons.Thermal | ThrottleReasons.Prochot);
        Assert.Contains("térmico", text);
        Assert.Contains("PROCHOT", text);
    }

    [Fact]
    public void Describe_ReportsUnknownBitsInsteadOfDroppingThem()
    {
        var text = ThrottleReasons.Describe(0x100);
        Assert.Contains("0x100", text);
    }
}