using System.Globalization;
using System.Management;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Aura.Core.Corpus;

/// <summary>Perfil de la máquina donde se grabó. Sin él, un corpus no es reproducible en otro equipo.</summary>
public sealed record HardwareProfile
{
    public string? Cpu { get; init; }
    public int? PhysicalCores { get; init; }
    public int? LogicalProcessors { get; init; }
    public double? RamGb { get; init; }
    public string? Machine { get; init; }
    public string? Os { get; init; }
    public string? OsBuild { get; init; }
    public string? Host { get; init; }

    /// <summary>
    /// Tres consultas WMI de solo lectura (una por clase). Se hacen una sola vez, al abrir el
    /// archivo: el perfil no cambia durante la grabación y el arranque no debe pagar de más.
    /// </summary>
    public static HardwareProfile Capture()
    {
        var profile = new HardwareProfile { Host = Environment.MachineName };

        profile = Read("SELECT Name, NumberOfCores, NumberOfLogicalProcessors FROM Win32_Processor", item => profile with
        {
            Cpu = Text(item, "Name"),
            PhysicalCores = Integer(item, "NumberOfCores"),
            LogicalProcessors = Integer(item, "NumberOfLogicalProcessors")
        }) ?? profile;

        profile = Read("SELECT Model, TotalPhysicalMemory FROM Win32_ComputerSystem", item => profile with
        {
            Machine = Text(item, "Model"),
            RamGb = Number(item, "TotalPhysicalMemory") is double bytes ? Math.Round(bytes / 1073741824.0, 1) : null
        }) ?? profile;

        profile = Read("SELECT Caption, BuildNumber FROM Win32_OperatingSystem", item => profile with
        {
            Os = Text(item, "Caption"),
            OsBuild = Text(item, "BuildNumber")
        }) ?? profile;

        return profile;
    }

    /// <summary>Primera fila de una consulta WMI. Si falla, el perfil queda incompleto y se sigue.</summary>
    private static HardwareProfile? Read(string query, Func<ManagementObject, HardwareProfile> read)
    {
        try
        {
            using var searcher = new ManagementObjectSearcher("root/CIMV2", query);
            foreach (ManagementObject item in searcher.Get())
            {
                using (item) return read(item);
            }
        }
        catch
        {
            // Sin WMI no hay perfil completo; no es motivo para no grabar.
        }

        return null;
    }

    private static string? Text(ManagementObject item, string property) =>
        item[property]?.ToString()?.Trim();

    private static int? Integer(ManagementObject item, string property) =>
        Number(item, property) is double value ? (int)value : null;

    private static double? Number(ManagementObject item, string property) =>
        double.TryParse(Text(item, property), NumberStyles.Float, CultureInfo.InvariantCulture, out var value)
            ? value
            : null;
}

/// <summary>
/// Cabecera del corpus: versión, versión de Aura, hash de la configuración efectiva y perfil de
/// hardware. La configuración completa se incrusta para que la verificación no dependa del estado
/// de la máquina: un corpus viejo se recalcula con la política con la que se grabó.
/// </summary>
public sealed record CorpusHeader
{
    public int V { get; init; } = CorpusFormat.Version;
    public string Kind { get; init; } = CorpusFormat.HeaderKind;
    public string Aura { get; init; } = "Aura";
    public string AuraVersion { get; init; } = "0.0.1";
    public DateTimeOffset StartedAt { get; init; }
    public int Hz { get; init; } = 1;
    public bool DryRun { get; init; } = true;
    public string SensorSource { get; init; } = "SystemSensorSource";
    public string ConfigHash { get; init; } = "";
    public AuraConfig Config { get; init; } = new();
    public HardwareProfile Hardware { get; init; } = new();
    public string? Notes { get; init; }

    public static CorpusHeader Capture(AuraConfig config, string aura, string auraVersion, DateTimeOffset startedAt, int hz, string? notes = null) => new()
    {
        Aura = aura,
        AuraVersion = auraVersion,
        StartedAt = startedAt,
        Hz = hz,
        ConfigHash = CorpusFormat.ComputeConfigHash(config),
        Config = config,
        Hardware = HardwareProfile.Capture(),
        Notes = notes
    };
}

/// <summary>Un corpus leído de disco.</summary>
public sealed record CorpusFile(CorpusHeader Header, IReadOnlyList<CorpusSample> Samples);

/// <summary>
/// Formato JSONL versionado: una cabecera y una muestra por línea. El orden de propiedades es el
/// del contrato; cualquier reescritura (Rust incluido) debe reproducir estos nombres.
/// </summary>
public static class CorpusFormat
{
    public const int Version = 1;
    public const string HeaderKind = "header";
    public const string SampleKind = "sample";
    public const string NewLine = "\n";

    public static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        WriteIndented = false,
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        Converters = { new JsonStringEnumConverter() }
    };

    /// <summary>SHA-256 de la configuración efectiva, con el mismo serializador que el JSONL.</summary>
    public static string ComputeConfigHash(AuraConfig config) =>
        "sha256:" + Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(config, Json))).ToLowerInvariant();

    public static StreamWriter CreateWriter(string path)
    {
        var directory = Path.GetDirectoryName(Path.GetFullPath(path));
        if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

        var writer = new StreamWriter(path, append: false, new UTF8Encoding(encoderShouldEmitUTF8Identifier: false))
        {
            NewLine = "\u000A",
            AutoFlush = false
        };
        return writer;
    }

    public static void WriteHeader(StreamWriter writer, CorpusHeader header)
    {
        writer.WriteLine(JsonSerializer.Serialize(header, Json));
        writer.Flush();
    }

    public static void WriteSample(StreamWriter writer, CorpusSample sample)
    {
        writer.WriteLine(JsonSerializer.Serialize(sample, Json));
        writer.Flush();
    }

    public static void Save(string path, CorpusHeader header, IEnumerable<CorpusSample> samples)
    {
        using var writer = CreateWriter(path);
        WriteHeader(writer, header);
        foreach (var sample in samples) WriteSample(writer, sample);
    }

    public static CorpusFile Load(string path)
    {
        CorpusHeader? header = null;
        var samples = new List<CorpusSample>();

        var lineNumber = 0;
        foreach (var line in File.ReadLines(path))
        {
            lineNumber++;
            if (string.IsNullOrWhiteSpace(line)) continue;

            JsonDocument document;
            try
            {
                document = JsonDocument.Parse(line);
            }
            catch (JsonException ex)
            {
                throw new InvalidDataException($"Línea {lineNumber}: JSON inválido ({ex.Message}).", ex);
            }

            using (document)
            {
                var root = document.RootElement;
                var version = root.TryGetProperty("v", out var v) ? v.GetInt32() : 0;
                if (version != Version)
                    throw new InvalidDataException($"Línea {lineNumber}: versión de corpus {version} no soportada (se espera {Version}).");

                var kind = root.TryGetProperty("kind", out var k) ? k.GetString() : null;
                if (header is null)
                {
                    if (kind != HeaderKind)
                        throw new InvalidDataException($"Línea {lineNumber}: la primera línea debe ser la cabecera.");

                    header = JsonSerializer.Deserialize<CorpusHeader>(line, Json)
                        ?? throw new InvalidDataException($"Línea {lineNumber}: cabecera ilegible.");
                    continue;
                }

                if (kind != SampleKind)
                    throw new InvalidDataException($"Línea {lineNumber}: se esperaba una muestra y llegó '{kind}'.");

                samples.Add(JsonSerializer.Deserialize<CorpusSample>(line, Json)
                    ?? throw new InvalidDataException($"Línea {lineNumber}: muestra ilegible."));
            }
        }

        if (header is null) throw new InvalidDataException("El archivo no contiene cabecera.");
        header.Config.Validate();
        return new CorpusFile(header, samples);
    }

    public static string Sha256File(string path)
    {
        using var stream = File.OpenRead(path);
        return "sha256:" + Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
    }

    public static string Format(double value) => value.ToString("0.###", CultureInfo.InvariantCulture);
}
