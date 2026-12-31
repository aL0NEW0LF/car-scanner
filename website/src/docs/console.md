The **Console** sends raw requests to the adapter and shows the replies as they come. It is meant for people who know the ELM327 and OBD commands.

## Try a request

| Request | What it asks                                     |
| ------- | ------------------------------------------------ |
| `010C`  | Engine speed                                     |
| `0105`  | Coolant temperature                              |
| `03`    | Stored fault codes                               |
| `ATRV`  | Voltage at the OBD port, measured by the adapter |
| `ATI`   | The adapter's version                            |

A reply starts with the address of the computer that sent it: `7E8` is the engine on most cars.

## What it asks before sending

A request that changes the car, such as `04`, which clears the fault codes, asks you to confirm first and says where it goes. So does a request that the app doesn't know.

Commands that would break the connection, such as `ATZ` or `ATSP`, are refused. Reconnect instead.

## Settings you type

A setting such as `ATSH7E1` applies to the requests you type after it, not to the rest of the app. If the connection drops, the setting is gone. The app tells you, and holds the next request back instead of sending it to the wrong place.
