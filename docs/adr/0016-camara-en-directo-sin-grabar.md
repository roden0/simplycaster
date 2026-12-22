# Cámara en directo por la malla, sin grabar

Los Participantes quieren verse mientras conversan, como referencia, igual que se escriben por el Chat. Decidimos añadir una **Cámara** opcional: vídeo en directo de cada Participante que viaja por la misma malla WebRTC que el audio (ADR-0005), que **no se graba** y que nunca puede perjudicar la calidad ni la sincronía del audio.

- **Transporte:** una pista de vídeo más en las mismas `RTCPeerConnection` de la malla, renegociada con la *perfect negotiation* que ya existe. Se captura con un `getUserMedia({ video })` aparte, sin tocar la captura del micrófono, así que no se abren dos capturas del mismo micrófono (ADR-0005) y la Pista no cambia: se graba en local como hasta ahora.
- **Mi Cámara:** apagada al entrar. Cada Participante la enciende o la apaga con un botón de doble estado junto al de silencio; el permiso del navegador se pide la primera vez que lo pulsa. Se usa la cámara por defecto del sistema, sin selector. El Anfitrión no tiene ningún control sobre la Cámara de los demás.
- **Estado:** el Coordinador guarda en memoria si la Cámara de cada Participante está encendida y lo reenvía por el WebSocket de la Sala, como el silencio (ADR-0014). No se escribe en `room.json`: al recargar o al perder la conexión con el Coordinador, la Cámara se apaga y hay que volver a encenderla.
- **Proteger el audio:** límites fijos, sin ajustes en la interfaz: resolución baja (del orden de 320×240 a 15 fps), unos 150 kbps por conexión como máximo, y prioridad `very-low` para el vídeo frente a `high` para el audio. El vídeo sigue igual durante la Toma, que es cuando más sirve ver las caras.
- **Interfaz:** el vídeo de cada Participante aparece en su tarjeta; el mío también, en espejo y sin audio. Con la Cámara apagada, la tarjeta queda como antes. En la sección de Participantes, un botón «Disable video» / «Enable video» deja de recibir el vídeo de los demás de verdad (los transceptores de vídeo pasan a `sendonly`), lo que ahorra mi bajada y CPU y la subida de quien me lo enviaba; no apaga mi Cámara. Es una preferencia local de ese navegador: el Coordinador no la conoce y no se guarda.

La Cámara no forma parte de lo que entrega SimplyCaster: no se graba, no se descarga y no va en las Tomas. El Coordinador nunca ve el vídeo: el TURN reenvía paquetes cifrados sin descifrarlos (ADR-0001).

## Considered Options

- **Una segunda malla solo para vídeo:** aísla el vídeo, pero duplica conexiones, señalización y relays del TURN sin ganar nada que no den la prioridad y los límites.
- **Un servidor de medios (SFU) en el Coordinador:** ahorraría subida a cada Participante, pero el Coordinador pasaría a manejar medios, en contra del ADR-0001 y de lo que el ADR-0005 ya descartó.
- **Deducir el estado de la pista recibida:** sin mensajes nuevos, pero una pista remota tarda en marcarse `muted` y cada navegador lo hace a su manera.
- **Que el Anfitrión controle la Cámara de otros,** como el silencio: encender la Cámara de alguien invade su intimidad más que un micrófono, y apagarla solo serviría por ancho de banda, que ya protegen los límites, el botón «Disable video» y el Chat.
- **Ocultar los vídeos solo en pantalla:** más simple, pero no ahorra bajada, CPU ni subida a nadie.
- **Fotogramas por el WebSocket** cuando no hay malla: el vídeo es secundario y, sin UDP, ya falta algo más importante, el audio en directo.

## Consequences

- Con la Sala llena y todas las Cámaras encendidas, la subida de cada Participante pasa de unos 200 kbps a unos 800 kbps. Compite con la subida tus de la Pista, que va por TCP y es reanudable: como mucho tarda más en dejar de estar «Sincronizando».
- El TURN reenvía más tráfico por cada conexión con relay.
- Sin UDP no hay directo (ADR-0005), y por tanto tampoco Cámara.
- Codificar vídeo compite por CPU con el grabador en equipos modestos. Los límites lo reducen, pero hay que comprobar que el AudioWorklet no pierde audio con la Cámara encendida.
- Hay que comprobar que los límites y la prioridad se respetan en Chrome, Firefox y Safari.
- Elegir otra cámara que la del sistema queda como posible mejora.
