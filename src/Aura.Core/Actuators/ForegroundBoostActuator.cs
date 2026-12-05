using System.Diagnostics;
using Aura.Core.Interop;

namespace Aura.Core.Actuators;

/// <summary>
/// Sube la prioridad de CPU del proceso en primer plano y la devuelve a su clase original.
///
/// Se usa <c>AboveNormal</c> por defecto y no <c>High</c>: el banco de latencia dio la misma
/// mejora (p95 20 ms → 2,1 ms frente a 1,6 ms) con menos capacidad de adelantar al audio y a
/// las herramientas del usuario. Nunca se toca un proceso de sistema, audio o seguridad, ni se
/// baja la prioridad de algo que ya venia alta.
/// </summary>
public sealed class ForegroundBoostActuator : IForegroundBoost, IDisposable
{
    private const uint Access = NativeMethods.ProcessSetInformation | NativeMethods.ProcessQueryLimitedInformation;

    // Procesos que no se elevan: nucleo del sistema, audio (un tirón se oye) y seguridad.
    private static readonly HashSet<string> Protected = new(StringComparer.OrdinalIgnoreCase)
    {
        "system", "idle", "registry", "memory compression", "memcompression",
        "smss", "csrss", "wininit", "winlogon", "services", "lsass", "lsaiso",
        "dwm", "fontdrvhost", "audiodg",
        "msmpeng", "nissrv", "mpdefendercore", "securityhealthservice", "securityhealthsystray"
    };

    private readonly object _gate = new();

    private IntPtr _handle;
    private int _pid;
    private uint _originalPriority;

    public static bool IsProtected(string processName) => Protected.Contains(processName.Replace(".exe", ""));

    public bool Hold(int pid, ForegroundBoostLevel level)
    {
        lock (_gate)
        {
            if (pid <= 0) { ReleaseLocked(); return false; }
            if (pid == _pid && _handle != IntPtr.Zero) return false;
            if (pid == Environment.ProcessId) { ReleaseLocked(); return false; }

            // Cambio de ventana: primero se restaura la anterior para no acumular elevaciones.
            ReleaseLocked();

            var name = NameOf(pid);
            if (name is null || IsProtected(name)) return false;

            var handle = NativeMethods.OpenProcess(Access, inheritHandle: false, (uint)pid);
            if (handle == IntPtr.Zero) return false;

            var original = NativeMethods.GetPriorityClass(handle);
            var target = level == ForegroundBoostLevel.High
                ? NativeMethods.HighPriorityClass
                : NativeMethods.AboveNormalPriorityClass;

            if (original == 0 || Rank(original) >= Rank(target))
            {
                NativeMethods.CloseHandle(handle);
                return false;
            }

            if (!NativeMethods.SetPriorityClass(handle, target))
            {
                NativeMethods.CloseHandle(handle);
                return false;
            }

            _handle = handle;
            _pid = pid;
            _originalPriority = original;
            return true;
        }
    }

    public bool Release()
    {
        lock (_gate) return ReleaseLocked();
    }

    private bool ReleaseLocked()
    {
        if (_handle == IntPtr.Zero) return false;

        try
        {
            NativeMethods.SetPriorityClass(_handle, _originalPriority);
        }
        finally
        {
            NativeMethods.CloseHandle(_handle);
            _handle = IntPtr.Zero;
            _pid = 0;
            _originalPriority = 0;
        }

        return true;
    }

    /// <summary>Orden real de las clases de prioridad, que no coincide con el valor del flag.</summary>
    private static int Rank(uint priorityClass) => priorityClass switch
    {
        0x00000100 => 6, // Realtime
        0x00000080 => 5, // High
        0x00008000 => 4, // AboveNormal
        0x00000020 => 3, // Normal
        0x00004000 => 2, // BelowNormal
        0x00000040 => 1, // Idle
        _ => 0
    };

    private static string? NameOf(int pid)
    {
        try
        {
            using var process = Process.GetProcessById(pid);
            return process.ProcessName;
        }
        catch
        {
            return null;
        }
    }

    public void Dispose() => Release();
}
