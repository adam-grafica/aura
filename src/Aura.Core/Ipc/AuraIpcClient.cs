using System.IO.Pipes;

namespace Aura.Core.Ipc;

/// <summary>Cliente del pipe del daemon. Reconecta cuando el daemon se reinicia.</summary>
public sealed class AuraIpcClient : IDisposable
{
    private readonly string _pipeName;
    private NamedPipeClientStream? _pipe;

    public AuraIpcClient(string? pipeName = null) => _pipeName = pipeName ?? AuraIpc.PipeName;
    private StreamReader? _reader;
    private StreamWriter? _writer;

    public bool IsConnected => _pipe?.IsConnected == true;

    public async Task<bool> ConnectAsync(TimeSpan timeout, CancellationToken ct)
    {
        Dispose();

        var pipe = new NamedPipeClientStream(".", _pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
        using var linked = CancellationTokenSource.CreateLinkedTokenSource(ct);
        linked.CancelAfter(timeout);

        try
        {
            await pipe.ConnectAsync(linked.Token).ConfigureAwait(false);
            _pipe = pipe;
            _reader = new StreamReader(pipe);
            _writer = new StreamWriter(pipe) { AutoFlush = true };
            return true;
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            pipe.Dispose();
            return false;
        }
        catch (IOException)
        {
            pipe.Dispose();
            return false;
        }
    }

    public async Task<AuraReply?> RequestAsync(AuraRequest request, CancellationToken ct)
    {
        if (_reader is null || _writer is null || _pipe?.IsConnected != true) return null;

        try
        {
            await _writer.WriteLineAsync(AuraIpc.Serialize(request)).ConfigureAwait(false);
            var line = await _reader.ReadLineAsync(ct).ConfigureAwait(false);
            return line is null ? null : AuraIpc.Deserialize<AuraReply>(line);
        }
        catch (IOException)
        {
            Dispose();
            return null;
        }
        catch (ObjectDisposedException)
        {
            return null;
        }
    }

    public void Dispose()
    {
        // El escritor vacía su búfer al cerrarse: si el daemon ya cortó, eso lanza. Un panel no
        // debe caerse por desconectar: se cierra todo sin propagar y se deja listo para reconectar.
        try { _writer?.Dispose(); } catch { /* pipe cerrado por el otro extremo */ }
        try { _reader?.Dispose(); } catch { /* idem */ }
        try { _pipe?.Dispose(); } catch { /* idem */ }

        _reader = null;
        _writer = null;
        _pipe = null;
    }
}
