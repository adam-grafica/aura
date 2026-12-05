using System.IO.Pipes;
using System.Text.Json;

namespace Aura.Core.Ipc;

/// <summary>Estado que el daemon publica al panel. Todo opcional es honesto: null = no hay dato.</summary>
public sealed record AuraStatus(
    string Source,
    int BatteryPercent,
    int? RemainingMwh,
    int? FullChargeMwh,
    int? DischargeRateMw,
    string Mode,
    string Profile,
    string Fluidity,
    double? QueueLength,
    double? DpcPercent,
    int BrightnessPercent,
    double? TemperatureC,
    bool ThermalThrottling,
    bool ThermalKnown,
    double IdleSeconds,
    int ForegroundPid,
    string? ForegroundName,
    int DaemonUptimeSeconds,
    double CpuTotalPercent = 0,
    double ForegroundCpuPercent = 0)
{
    /// <summary>Autonomía proyectada por consumo de capacidad; null si no hay datos suficientes.</summary>
    public double? ProjectedHours
    {
        get
        {
            if (DischargeRateMw is not int rate || rate <= 0) return null;
            if (RemainingMwh is not int remaining || remaining <= 0) return null;
            return Math.Round(remaining / (double)rate, 2);
        }
    }

    public double? Watts => DischargeRateMw is int mw ? Math.Round(mw / 1000.0, 2) : null;
}

public sealed record AuraRequest(string Command, string? Argument = null);

public sealed record AuraReply(bool Ok, string? Error = null, AuraStatus? Status = null);

/// <summary>
/// Protocolo del panel: una línea JSON por petición y una por respuesta. Los comandos son una
/// lista cerrada; cualquier otra cosa se rechaza sin ejecutar nada.
/// </summary>
public static class AuraIpc
{
    public const string PipeName = "Aura.Agent.v1";

    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNameCaseInsensitive = true
    };

    public static readonly IReadOnlySet<string> Commands = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
    {
        "status", "mode"
    };

    public static string Serialize<T>(T value) => JsonSerializer.Serialize(value, Options);

    public static T? Deserialize<T>(string line) where T : class
    {
        try
        {
            return JsonSerializer.Deserialize<T>(line, Options);
        }
        catch (JsonException)
        {
            return null;
        }
    }
}

/// <summary>
/// Servidor del pipe del daemon. Acepta un cliente a la vez (el panel) y responde en el mismo
/// hilo: el manejador debe ser rápido y no bloquear.
/// </summary>
public sealed class AuraIpcServer
{
    private readonly Func<AuraRequest, AuraReply> _handler;

    public AuraIpcServer(Func<AuraRequest, AuraReply> handler) => _handler = handler;

    public async Task RunAsync(CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            NamedPipeServerStream? server = null;
            try
            {
                server = new NamedPipeServerStream(
                    AuraIpc.PipeName,
                    PipeDirection.InOut,
                    maxNumberOfServerInstances: 1,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous);

                await server.WaitForConnectionAsync(ct).ConfigureAwait(false);
                await ServeAsync(server, ct).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (IOException)
            {
                // El cliente se fue a mitad de escritura: se acepta el siguiente.
            }
            finally
            {
                server?.Dispose();
            }
        }
    }

    private async Task ServeAsync(NamedPipeServerStream server, CancellationToken ct)
    {
        using var reader = new StreamReader(server);
        await using var writer = new StreamWriter(server) { AutoFlush = true };

        while (!ct.IsCancellationRequested && server.IsConnected)
        {
            var line = await reader.ReadLineAsync(ct).ConfigureAwait(false);
            if (line is null) return;

            var request = AuraIpc.Deserialize<AuraRequest>(line);
            AuraReply reply;

            if (request is null || string.IsNullOrWhiteSpace(request.Command))
                reply = new AuraReply(false, "Petición inválida.");
            else if (!AuraIpc.Commands.Contains(request.Command))
                reply = new AuraReply(false, $"Comando no permitido: {request.Command}.");
            else
            {
                try
                {
                    reply = _handler(request);
                }
                catch (Exception ex)
                {
                    reply = new AuraReply(false, ex.Message);
                }
            }

            await writer.WriteLineAsync(AuraIpc.Serialize(reply)).ConfigureAwait(false);
        }
    }
}
