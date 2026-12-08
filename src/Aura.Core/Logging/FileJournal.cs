using System.Globalization;

namespace Aura.Core.Logging;

/// <summary>Diario append-only por día. Escribir nunca lanza: el agente no puede morir por el log.</summary>
public sealed class FileJournal : IJournal
{
    private readonly object _gate = new();
    private readonly bool _echo;
    private readonly string _directory;

    public FileJournal(bool echo = true, string? directory = null)
    {
        _echo = echo;
        _directory = directory ?? StoragePaths.LogDirectory;
    }

    public string DirectoryPath => _directory;

    public void Write(string message)
    {
        var now = DateTimeOffset.Now;
        var line = $"{now:yyyy-MM-dd HH:mm:ss}  {message}";

        if (_echo) Console.WriteLine(line);

        lock (_gate)
        {
            try
            {
                Directory.CreateDirectory(_directory);
                var path = Path.Combine(_directory, $"aura-{now:yyyyMMdd}.log");
                File.AppendAllText(path, line + Environment.NewLine);
            }
            catch
            {
                // El log nunca debe tumbar al agente.
            }
        }
    }

    /// <summary>Borra los diarios con más de <paramref name="keepDays"/> días. Devuelve cuántos borró.</summary>
    public int Purge(DateTimeOffset now, int keepDays)
    {
        var deleted = 0;

        try
        {
            if (!Directory.Exists(_directory)) return 0;

            foreach (var file in Directory.EnumerateFiles(_directory, "aura-*.log"))
            {
                var name = Path.GetFileNameWithoutExtension(file);
                if (name.Length != 13) continue;                    // aura-yyyyMMdd

                if (!DateTime.TryParseExact(name[5..], "yyyyMMdd", CultureInfo.InvariantCulture,
                        DateTimeStyles.None, out var date))
                    continue;

                if ((now.Date - date.Date).TotalDays > keepDays)
                {
                    try
                    {
                        File.Delete(file);
                        deleted++;
                    }
                    catch
                    {
                        // Archivo en uso: se intentará en el siguiente arranque.
                    }
                }
            }
        }
        catch
        {
            // Sin directorio legible no hay nada que purgar.
        }

        return deleted;
    }
}