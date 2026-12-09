# Chat de Sala por el Coordinador, solo en memoria

Los Participantes necesitan comunicarse sin audio: si a alguien le falla el micrófono, o para dar una nota a quien está hablando («habla más despacio», «ve terminando») sin que se oiga en las Pistas. Decidimos añadir un **chat de Sala** sencillo: mensajes de texto a toda la Sala o a un solo Participante, que viajan por el WebSocket de la Sala y que **el Coordinador guarda solo en memoria** mientras la Sala está abierta.

- **Transporte:** el WebSocket de la Sala, que ya existe. El Coordinador reenvía cada mensaje con el nombre de quien lo escribe y su hora en el reloj del Coordinador. Funciona aunque falle el directo (una red sin UDP, ADR-0005), que es justo cuando más falta hace.
- **Destino:** toda la Sala, o un Participante. Un mensaje privado solo se entrega a quien lo escribe y a quien lo recibe.
- **Historial:** los últimos 100 mensajes, en memoria. Quien entra o recarga la página recibe los que puede ver, para no perder la conversación justo cuando recarga por un problema de micrófono. Nunca se escriben en disco: no están en `room.json` ni en ninguna copia de seguridad, y desaparecen al cerrar la Sala o al reiniciar el Coordinador.
- **Límites:** 500 caracteres por mensaje. No hay límite de ritmo: solo escriben los Participantes invitados, como mucho 5.
- **Avisos:** solo visuales. Sin sonido, que podría colarse en las Pistas o distraer mientras se graba, y sin notificaciones del sistema, que piden permiso.
  - En pantallas anchas, el chat es una barra lateral fija a la derecha, siempre a la vista. Un mensaje privado para mí enciende su borde hasta que hago clic o escribo en ella.
  - En mis mensajes, las burbujas van a la derecha; las de los demás, a la izquierda con su nombre. Los privados llevan su dirección (`host → you`, `→ ana`) y, los que recibo, otro tono: nunca solo el color.
  - Un mensaje está sin leer si llega con el chat fuera de la vista (pestaña en segundo plano o, en pantallas estrechas, fuera de pantalla). Los sin leer se cuentan en el título de la pestaña y, en pantallas estrechas, el último aparece en una barra fija abajo que lleva al chat.
  - La lista de mensajes es un registro (`role="log"`) para que los lectores de pantalla anuncien los nuevos.

El chat no forma parte de lo que entrega SimplyCaster: no se graba, no se descarga y no va en las Tomas.

## Considered Options

- **Canal de datos WebRTC**, por la malla del directo: el texto no pasaría por el Coordinador, pero no llega cuando falla la conexión en directo, y entonces es cuando más se necesita.
- **Sin historial**, solo para quien esté conectado: más simple, pero quien recarga por un problema pierde justo la conversación sobre ese problema.
- **Guardarlo con la Sala**: serviría de registro de la sesión, pero convierte una herramienta de conversación en un dato duradero que habría que proteger, copiar y borrar.
- **Solo mensajes a toda la Sala**: más simple, pero una nota a una persona la leerían todos.

## Consequences

- Un reinicio del Coordinador con la Sala abierta borra el chat, aunque la Sala siga (ADR-0007).
- El Coordinador puede leer los mensajes mientras los tiene en memoria: no hay cifrado de extremo a extremo. Como con el audio, quien administra la instancia tiene acceso a lo que pasa por ella.
- El texto se muestra siempre como texto, nunca como HTML.
