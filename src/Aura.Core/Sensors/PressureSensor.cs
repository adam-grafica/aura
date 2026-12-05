using Aura.Core.Interop;

namespace Aura.Core.Sensors;

/// <summary>
/// Una lectura de presion del sistema. Cada senal es opcional: si el contador aun no esta
/// abierto o el equipo no lo publica, el campo queda en <c>null</c> en vez de inventar un cero.
/// </summary>
public readonly record struct PressureSample(double? QueueLength, double? DpcPercent)
{
    public bool Known => QueueLength is not null || DpcPercent is not null;
}

/// <summary>
/// Presion del procesador para el FluidityGuard: longitud de la cola de CPU y porcentaje de
/// tiempo en DPC.
///
/// Coste medido en este Latitude 5400 (i5-8265U):
///   % DPC Time              0,02 ms por lectura
///   Processor Queue Length  2,84 ms por lectura, pero 6,2 s la PRIMERA apertura
///
/// Por eso la apertura se hace una sola vez en segundo plano. Hasta que termina, <see cref="Current"/>
/// devuelve "desconocido" y el guard no limita nada (fail-open): es preferible no actuar a
/// congelar el bucle del gobernador.
/// </summary>
public sealed class PressureSensor
{
    private const string QueuePath = @"\System\Processor Queue Length";
    private const string DpcPath = @"\Processor Information(_Total)\% DPC Time";

    private readonly object _gate = new();

    private IntPtr _queueQuery;
    private IntPtr _queueCounter;
    private IntPtr _dpcQuery;
    private IntPtr _dpcCounter;

    private bool _queueReady;
    private bool _dpcReady;
    private int _started;

    public PressureSample Current
    {
        get
        {
            EnsureOpen();

            double? queue = null;
            double? dpc = null;

            lock (_gate)
            {
                if (_queueReady && TryRead(_queueQuery, _queueCounter, out var q)) queue = q;
                if (_dpcReady && TryRead(_dpcQuery, _dpcCounter, out var d)) dpc = d;
            }

            return new PressureSample(queue, dpc);
        }
    }

    /// <summary>Lanza la apertura en segundo plano una sola vez. No bloquea.</summary>
    public void EnsureOpen()
    {
        if (Interlocked.Exchange(ref _started, 1) != 0) return;

        Task.Run(() =>
        {
            // DPC primero: abre en 20 ms y deja una senal util mientras la cola calienta.
            if (Open(DpcPath, out var dpcQuery, out var dpcCounter))
            {
                // Contador de tasa: la primera recoleccion solo fija la base.
                NativeMethods.PdhCollectQueryData(dpcQuery);
                lock (_gate)
                {
                    _dpcQuery = dpcQuery;
                    _dpcCounter = dpcCounter;
                    _dpcReady = true;
                }
            }

            if (Open(QueuePath, out var queueQuery, out var queueCounter))
            {
                NativeMethods.PdhCollectQueryData(queueQuery);
                lock (_gate)
                {
                    _queueQuery = queueQuery;
                    _queueCounter = queueCounter;
                    _queueReady = true;
                }
            }
        });
    }

    private static bool Open(string path, out IntPtr query, out IntPtr counter)
    {
        counter = IntPtr.Zero;
        if (NativeMethods.PdhOpenQuery(null, UIntPtr.Zero, out query) != 0) return false;
        return NativeMethods.PdhAddEnglishCounter(query, path, UIntPtr.Zero, out counter) == 0;
    }

    private static bool TryRead(IntPtr query, IntPtr counter, out double value)
    {
        value = 0;
        if (NativeMethods.PdhCollectQueryData(query) != 0) return false;
        if (NativeMethods.PdhGetFormattedCounterValue(counter, NativeMethods.PdhFmtDouble, IntPtr.Zero, out var formatted) != 0)
            return false;

        // CStatus distinto de cero = muestra invalida (habitual en la primera lectura de una tasa).
        if (formatted.CStatus != 0) return false;

        value = Math.Max(0, formatted.DoubleValue);
        return true;
    }
}