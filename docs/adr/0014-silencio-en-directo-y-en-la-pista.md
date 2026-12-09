# El silencio de un Participante llega al directo y a su Pista

Un Participante puede **silenciarse** con un botón de doble estado (en: *mute*), por ejemplo para toser o estornudar, y el Anfitrión puede silenciar a cualquiera (si alguien mete ruido) y volver a activarlo. Mientras está silenciado, los demás no lo oyen en directo y **su Pista graba silencio**. Además, cada tarjeta de Participante muestra una señal visual de que llega su audio.

- **Cómo se silencia:** el navegador del Participante desactiva su pista de micrófono (`track.enabled = false`). Como el directo y la Pista salen de la misma captura (ADR-0005), los dos reciben silencio a la vez, sin tocar el grabador. La Pista sigue avanzando muestra a muestra, con su duración y sus Marcas de deriva intactas, así que la alineación no cambia. El Tono de sincronía se genera aparte y se graba aunque el Participante empiece la Toma silenciado.
- **Quién decide:** el estado lo guarda el Coordinador para cada Participante y lo ven todos en la Sala, como "conectado" o "sincronizando". El Participante cambia el suyo; el Anfitrión, el de cualquiera, en los dos sentidos. El Coordinador lo reenvía al navegador afectado, que lo aplica. Si ese navegador está desconectado o se recarga, lo aplica al volver, antes de grabar nada.
- **La señal visual:** cada navegador mide el audio que ya recibe en directo de cada Participante, y el suyo con el medidor que ya tiene. No añade tráfico y muestra lo que de verdad se oye.

El Coordinador sigue sin tocar el audio: solo guarda y reenvía un estado (ADR-0001).

## Considered Options

- **Silenciar solo el directo**, y dejar la tos en la Pista para cortarla al editar: no se pierde nada nunca, pero el Participante espera que lo que silencia no quede grabado, y el Anfitrión que el ruido desaparezca de la Pista.
- **Que el Anfitrión solo pueda silenciar**, y la reactivación quede en manos de cada Participante (lo habitual en videollamadas): protege más la intimidad, pero un Participante que no sabe reactivarse deja la Toma sin su voz hasta que alguien se lo explica.
- **Marcar los tramos silenciados** en los metadatos de la Toma en vez de grabar silencio: no pierde audio, pero obliga a quien edita a aplicarlos a mano y el Coordinador no procesa audio para hacerlo por él.
- **Nivel de audio enviado por el Coordinador** para la señal visual: funcionaría sin directo, pero añade unos 4 mensajes por segundo y Participante a cambio de nada que no muestre ya el audio recibido.

## Consequences

- **Silenciar es irreversible para la Pista:** lo que se diga silenciado no existe en ningún fichero. La interfaz tiene que dejar muy claro a cada Participante cuándo está silenciado, y quién lo hizo si fue el Anfitrión.
- **El Anfitrión puede volver a activar el micrófono de otro**, y eso graba su Pista sin que esa persona haya pulsado nada. El aviso en su pantalla es la única garantía; se asume porque todos entran en la Sala sabiendo que se graba.
- Mientras está silenciado, el detector de micrófono mudo (`silent`) no debe avisar: el silencio es voluntario.
- Sin conexión en directo con alguien (red sin UDP, ADR-0005) no se ve su señal, aunque su Pista se grabe bien.
- Se apoya en que los navegadores soportados entreguen silencio a la Web Audio API con la pista desactivada, como pide la especificación. Hay que comprobarlo en Chrome, Firefox y Safari antes de darlo por bueno.
