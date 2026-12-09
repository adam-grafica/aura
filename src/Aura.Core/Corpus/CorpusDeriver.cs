using Aura.Core.Actuators;
using Aura.Core.Governance;

namespace Aura.Core.Corpus;

/// <summary>
/// Genera un corpus derivado: toma un corpus de origen y re-graba las mismas muestras cambiando
/// la fuente de energía y, opcionalmente, otros campos de sensor, recalculando la decisión con el
/// gobernador real para que el resultado sea un oraculo válido que cualquier motor pueda reproducir.
///
/// Sirve para cubrir ramos no alcanzados en el corpus original: el corpus de paridad R1 es todo
/// <c>Ac</c>, así que las ramas de batería solo tenían prueba unitaria. Derivándolo a batería se
/// obtiene un segundo oraculo sobre el que exigir 0 desaciertos al motor Rust.
///
/// La decisión se recalcula exactamente como <see cref="CorpusVerifier"/>: misma fuente fija, mismo
/// reloj congelado, mismo actuador de pruebas y el mismo gobernador. Lo único que cambia es la
/// fuente y los campos de sensor que <paramref name="options"/> pida tocar; el resto de los
/// sensores, el instante, la entrada, el coste y los errores se mantienen intactos.
/// </summary>
public static class CorpusDeriver
{
    /// <summary>
    /// Opciones para derivar más allá de la fuente de energía. Cada valor nulo u omisión deja el
    /// campo de sensor tal como estaba en el corpus de origen; solo se tocan los que se piden:
    /// <list type="bullet">
    ///   <item><term><see cref="BatteryPercent"/></term> — fija <c>Sensors.BatteryPercent</c>.</item>
    ///   <item><term><see cref="IdleSeconds"/></term> — fija <c>Sensors.IdleSeconds</c> (inactividad).</item>
    ///   <item><term><see cref="Thermal"/></term> — si es <c>true</c>, fija <c>TemperatureC = 95</c>,
    ///         <c>ThrottleKnown = true</c> y <c>ThrottleReasons</c> con el bit térmico de ACPI
    ///         (<see cref="SensorSnapshot.ThermalMask"/> &amp; 0x01, el límite térmico).</item>
    /// </list>
    /// </summary>
    public sealed record DeriveOptions
    {
        /// <summary>Porcentaje de batería que fijan todas las muestras derivadas.</summary>
        public int? BatteryPercent { get; init; }

        /// <summary>Segundos de inactividad que fijan todas las muestras derivadas.</summary>
        public double? IdleSeconds { get; init; }

        /// <summary>Si es <c>true</c>, marca cada muestra como con limitación térmica activa.</summary>
        public bool Thermal { get; init; }
    }

    /// <summary>
    /// Deriva el corpus a la fuente <paramref name="source"/> indicada, añadiendo <paramref name="note"/>
    /// a las notas de la cabecera y, si <paramref name="options"/> no es nulo, forzando los campos de
    /// sensor que especifica. Devuelve la cabecera derivada y las muestras recalculadas.
    /// </summary>
    /// <param name="corpus">Corpus de origen ya leído de disco.</param>
    /// <param name="source">Fuente de energía a la que derivar cada muestra.</param>
    /// <param name="note">Nota que se añade a las de la cabecera de origen.</param>
    /// <param name="options">Campos de sensor opcionales a forzar; <c>null</c> es derivación solo de fuente.</param>
    public static (CorpusHeader Header, IReadOnlyList<CorpusSample> Samples) Derive(
        CorpusFile corpus, PowerSource source, string note, DeriveOptions? options = null)
    {
        var header = corpus.Header with
        {
            Notes = string.IsNullOrWhiteSpace(corpus.Header.Notes) ? note : $"{corpus.Header.Notes} · {note}"
        };

        // Mismo mecanismo que el verificador: la decisión se recalcula sobre sensores + reloj,
        // no se hereda de la muestra de origen.
        var actuator = new DryRunActuator();
        var sensorSource = new FixedSensorSource();
        var clock = new FixedClock();
        var governor = new Governor(
            header.Config, sensorSource, actuator, clock, new NullJournal(), NullEcoQosCoordinator.Instance);

        var samples = new List<CorpusSample>(corpus.Samples.Count);
        foreach (var original in corpus.Samples)
        {
            var sensors = original.Sensors is null
                ? null
                : original.Sensors with { Source = source };

            if (sensors is not null && options is not null)
            {
                sensors = sensors with
                {
                    BatteryPercent = options.BatteryPercent ?? sensors.BatteryPercent,
                    IdleSeconds = options.IdleSeconds ?? sensors.IdleSeconds
                };

                if (options.Thermal)
                {
                    // El bit térmico de ACPI es el 0x01 (límite térmico); es el que el
                    // ThermalThrottling de SensorSnapshot reconoce vía ThermalMask.
                    sensors = sensors with
                    {
                        TemperatureC = 95,
                        ThrottleKnown = true,
                        ThrottleReasons = (sensors.ThrottleReasons ?? 0) | 0x01
                    };
                }
            }

            clock.Now = original.At;
            sensorSource.Snapshot = CorpusSensors.ToSnapshot(sensors);
            governor.Mode = original.Input.Mode;

            var callsBefore = actuator.Calls.Count;
            governor.TickAsync(CancellationToken.None).GetAwaiter().GetResult();
            var calls = actuator.Calls.Skip(callsBefore).ToArray();

            samples.Add(new CorpusSample
            {
                I = original.I,
                At = original.At,
                Input = original.Input,
                Sensors = sensors,
                Decision = CorpusDecision.From(governor.LastDecision, calls),
                Cost = original.Cost,
                Errors = original.Errors
            });
        }

        return (header, samples);
    }
}
