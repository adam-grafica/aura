using System.Text.Json;

namespace Aura.Core.Health;

/// <summary>
/// Última vuelta del daemon. <paramref name="UptimeMs"/> es el reloj monótono del equipo
/// (<see cref="Environment.TickCount64"/>): sirve para medir antigüedad sin que un salto del
/// reloj de pared (reanudar tras suspensión) parezca un cuelgue.
/// </summary>
public sealed record HeartbeatState(DateTimeOffset At, string Phase, long Iteration, long UptimeMs = 0);

/// <summary>
/// Latido del daemon: una línea JSON reescrita al final de cada vuelta. Leer o escribir nunca
/// lanza; si no se puede escribir (permisos, disco lleno) el daemon sigue gobernando sin latido.
/// </summary>
public sealed class Heartbeat
{
    private readonly object _gate = new();
    private readonly string _path;
    private readonly IClock _clock;
    private long _iteration;

    public Heartbeat(string path, IClock clock)
    {
        _path = path;
        _clock = clock;
    }

    public HeartbeatState Beat(string phase)
    {
        lock (_gate)
        {
            var state = new HeartbeatState(_clock.Now, phase, ++_iteration, Environment.TickCount64);
            Write(state);
            return state;
        }
    }

    /// <summary>Estado del último latido; null si el archivo falta, está vacío o no es válido.</summary>
    public HeartbeatState? Read()
    {
        try
        {
            if (!File.Exists(_path)) return null;

            var text = File.ReadAllText(_path);
            if (string.IsNullOrWhiteSpace(text)) return null;

            var state = JsonSerializer.Deserialize<HeartbeatState>(text);
            return string.IsNullOrWhiteSpace(state?.Phase) ? null : state;
        }
        catch
        {
            // Un latido ilegible es ausencia de latido, no una excepción para el llamador.
            return null;
        }
    }

    private void Write(HeartbeatState state)
    {
        string? temporary = null;
        try
        {
            var directory = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

            // Se escribe aparte y se mueve encima: un lector nunca ve media línea.
            temporary = _path + ".tmp-" + Guid.NewGuid().ToString("N");
            File.WriteAllText(temporary, JsonSerializer.Serialize(state));
            File.Move(temporary, _path, overwrite: true);
            temporary = null;
        }
        catch
        {
            // Sin latido el agente sigue gobernando: no se propaga el fallo de escritura.
        }
        finally
        {
            if (temporary is not null)
            {
                try { File.Delete(temporary); } catch { /* resto de arranque lo limpia */ }
            }
        }
    }
}
