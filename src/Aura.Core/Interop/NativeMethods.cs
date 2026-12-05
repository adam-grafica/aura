using System.Runtime.InteropServices;

namespace Aura.Core.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct SYSTEM_POWER_STATUS
{
    public byte ACLineStatus;
    public byte BatteryFlag;
    public byte BatteryLifePercent;
    public byte SystemStatusFlag;
    public uint BatteryLifeTime;
    public uint BatteryFullLifeTime;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FILETIME
{
    public uint Low;
    public uint High;
    public ulong ToUInt64() => ((ulong)High << 32) | Low;
}

[StructLayout(LayoutKind.Sequential)]
internal struct LASTINPUTINFO
{
    public uint cbSize;
    public uint dwTime;
}

[StructLayout(LayoutKind.Sequential)]
internal struct PROCESS_POWER_THROTTLING_STATE
{
    public uint Version;
    public uint ControlMask;
    public uint StateMask;
}

// Disposición verificada empíricamente contra WMI BatteryStatus en este equipo:
// offsets 8=FullChargeCapacity, 12=RemainingCapacity, 16=Rate (negativo al descargar), 20=Voltage.
[StructLayout(LayoutKind.Sequential)]
internal struct SYSTEM_BATTERY_STATE
{
    public byte AcOnline;
    public byte BatteryPresent;
    public byte Charging;
    public byte Discharging;
    public byte BatteryCritical;
    public byte BatteryLow;
    public ushort Reserved;
    public uint FullChargeCapacity;
    public uint RemainingCapacity;
    public int Rate;
    public uint Voltage;
    public uint DefaultAlert1;
    public uint DefaultAlert2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct PDH_FMT_COUNTERVALUE_DOUBLE
{
    public uint CStatus;
    public double DoubleValue;
}

internal static class NativeMethods
{
    internal const uint PdhFmtDouble = 0x00000200;
    internal const int SystemBatteryState = 5;

    internal const uint ProcessSetInformation = 0x0200;
    internal const uint ProcessQueryLimitedInformation = 0x1000;
    internal const int ProcessPowerThrottling = 4;
    internal const uint PowerThrottlingExecutionSpeed = 0x1;

    // Modo de fondo documentado: baja prioridad de CPU, memoria y E/S a la vez. Reversible.
    internal const uint ProcessModeBackgroundBegin = 0x00100000;
    internal const uint ProcessModeBackgroundEnd = 0x00200000;

    internal const byte AcLineOnline = 1;
    internal const byte BatteryPercentUnknown = 255;

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerSetActiveOverlayScheme(ref Guid overlayGuid);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerGetActualOverlayScheme(out Guid overlayGuid);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerGetEffectiveOverlayScheme(out Guid overlayGuid);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerGetActiveScheme(IntPtr userRootPowerKey, out IntPtr activePolicyGuid);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerReadACValueIndex(IntPtr rootPowerKey, ref Guid schemeGuid, ref Guid subGroupGuid, ref Guid settingGuid, out uint valueIndex);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerReadDCValueIndex(IntPtr rootPowerKey, ref Guid schemeGuid, ref Guid subGroupGuid, ref Guid settingGuid, out uint valueIndex);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerWriteACValueIndex(IntPtr rootPowerKey, ref Guid schemeGuid, ref Guid subGroupGuid, ref Guid settingGuid, uint valueIndex);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint PowerWriteDCValueIndex(IntPtr rootPowerKey, ref Guid schemeGuid, ref Guid subGroupGuid, ref Guid settingGuid, uint valueIndex);

    [DllImport("powrprof.dll", SetLastError = true)]
    internal static extern uint CallNtPowerInformation(int informationLevel, IntPtr inputBuffer, uint inputBufferSize, IntPtr outputBuffer, uint outputBufferSize);

    [DllImport("kernel32.dll")]
    internal static extern IntPtr LocalFree(IntPtr handle);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool GetSystemPowerStatus(out SYSTEM_POWER_STATUS status);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool GetSystemTimes(out FILETIME idleTime, out FILETIME kernelTime, out FILETIME userTime);

    [DllImport("user32.dll")]
    internal static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    internal static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern bool GetLastInputInfo(ref LASTINPUTINFO info);

    [DllImport("kernel32.dll")]
    internal static extern uint GetActiveProcessorCount(ushort groupNumber);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern IntPtr OpenProcess(uint access, bool inheritHandle, uint processId);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool CloseHandle(IntPtr handle);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool SetProcessInformation(IntPtr process, int informationClass, ref PROCESS_POWER_THROTTLING_STATE information, uint informationLength);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern bool SetPriorityClass(IntPtr process, uint priorityClass);

    [DllImport("kernel32.dll")]
    internal static extern uint GetPriorityClass(IntPtr process);

    [DllImport("kernel32.dll")]
    internal static extern IntPtr GetCurrentProcess();

    // Clases de prioridad documentadas. El proceso del primer plano sube a High solo mientras
    // tiene el foco; al cambiar de ventana vuelve a Normal.
    internal const uint NormalPriorityClass = 0x00000020;
    internal const uint AboveNormalPriorityClass = 0x00008000;
    internal const uint HighPriorityClass = 0x00000080;

    // Resolución del temporizador del proceso: desde Windows 10 2004 afecta solo a este proceso,
    // así que la sonda puede medir Sleep(10) sin alterar el resto del sistema.
    [DllImport("winmm.dll", SetLastError = true)]
    internal static extern uint timeBeginPeriod(uint uPeriod);

    [DllImport("winmm.dll", SetLastError = true)]
    internal static extern uint timeEndPeriod(uint uPeriod);

    [DllImport("pdh.dll", CharSet = CharSet.Unicode, EntryPoint = "PdhOpenQueryW")]
    internal static extern uint PdhOpenQuery(string? dataSource, UIntPtr userData, out IntPtr query);

    [DllImport("pdh.dll", CharSet = CharSet.Unicode, EntryPoint = "PdhAddEnglishCounterW")]
    internal static extern uint PdhAddEnglishCounter(IntPtr query, string fullCounterPath, UIntPtr userData, out IntPtr counter);

    [DllImport("pdh.dll", CharSet = CharSet.Unicode, EntryPoint = "PdhExpandWildCardPathW")]
    internal static extern uint PdhExpandWildCardPath(string? dataSource, string wildCardPath, IntPtr buffer, ref uint bufferLength, uint flags);

    [DllImport("pdh.dll")]
    internal static extern uint PdhCollectQueryData(IntPtr query);

    [DllImport("pdh.dll")]
    internal static extern uint PdhGetFormattedCounterValue(IntPtr counter, uint format, IntPtr type, out PDH_FMT_COUNTERVALUE_DOUBLE value);

    [DllImport("pdh.dll")]
    internal static extern uint PdhCloseQuery(IntPtr query);

    internal const uint EsContinuous = 0x80000000;
    internal const uint EsSystemRequired = 0x00000001;
    internal const uint EsDisplayRequired = 0x00000002;

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern uint SetThreadExecutionState(uint flags);
}