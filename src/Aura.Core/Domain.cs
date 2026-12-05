namespace Aura.Core;

public enum AuraMode { Auto, Performance, Eco, Pause }
public enum PowerProfile { Eco, Balanced, Performance }
public enum PowerSource { Ac, Battery }

public readonly record struct SensorSnapshot(
    PowerSource Source,
    int BatteryPercent,
    int? DischargeRateMw,
    double CpuTotalPercent,
    double ForegroundCpuPercent,
    int ForegroundPid,
    bool UserActive,
    TimeSpan IdleTime,
    int BrightnessPercent,
    double? TemperatureC,
    uint ThrottleReasons = 0,
    bool ThrottleKnown = false,
    double? CpuQueueLength = null,
    double? DpcPercent = null)
{
    // ACPI: 0x1 = limite termico, 0x8 = PROCHOT del procesador. Los limites de potencia y
    // corriente (0x2, 0x4) son parte del presupuesto turbo normal y no se tratan como averia.
    public const uint ThermalMask = 0x09;

    public bool ThermalThrottling => (ThrottleReasons & ThermalMask) != 0;
}