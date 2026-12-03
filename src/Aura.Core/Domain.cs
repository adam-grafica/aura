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
    double? TemperatureC);