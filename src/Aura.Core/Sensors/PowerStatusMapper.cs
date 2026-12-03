namespace Aura.Core.Sensors;

public static class PowerStatusMapper
{
    public static PowerSource Source(byte acLineStatus) =>
        acLineStatus == 1 ? PowerSource.Ac : PowerSource.Battery;

    public static int Percent(byte batteryLifePercent) =>
        batteryLifePercent == 255 ? -1 : batteryLifePercent;
}