using Aura.Core.Sensors;

namespace Aura.Core.Tests;

public class PowerMappingTests
{
    [Fact]
    public void AcLineStatus_MapsToAc_WhenFlagIsOne()
    {
        Assert.Equal(PowerSource.Ac, PowerStatusMapper.Source(1));
    }

    [Theory]
    [InlineData(0)]
    [InlineData(255)]
    public void AcLineStatus_MapsToBattery_Otherwise(byte value)
    {
        Assert.Equal(PowerSource.Battery, PowerStatusMapper.Source(value));
    }

    [Fact]
    public void UnknownBatteryPercent_MapsToMinusOne()
    {
        Assert.Equal(-1, PowerStatusMapper.Percent(255));
    }

    [Fact]
    public void KnownBatteryPercent_IsPreserved()
    {
        Assert.Equal(87, PowerStatusMapper.Percent(87));
    }
}