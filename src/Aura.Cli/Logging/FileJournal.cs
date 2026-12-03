using Aura.Core;

namespace Aura.Cli.Logging;

public sealed class FileJournal : IJournal
{
    private readonly object _gate = new();
    private readonly bool _echo;

    public FileJournal(bool echo = true)
    {
        _echo = echo;
    }

    public void Write(string message)
    {
        var line = $"{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss}  {message}";

        if (_echo) Console.WriteLine(line);

        lock (_gate)
        {
            try
            {
                StoragePaths.EnsureDirectory(StoragePaths.LogDirectory);
                var path = Path.Combine(StoragePaths.LogDirectory, $"aura-{DateTimeOffset.Now:yyyyMMdd}.log");
                File.AppendAllText(path, line + Environment.NewLine);
            }
            catch
            {
                // El log nunca debe tumbar al agente.
            }
        }
    }
}