# Security policy

## Report a security issue privately

Use [Report a vulnerability](https://github.com/Mindik/agent-trace/security/advisories/new) on GitHub when it is available. If this repository does not offer private reports, contact the maintainer through an existing private channel or open an issue asking only for a private contact method. Keep the vulnerability and its reproduction out of public issues, comments and pull requests.

Describe the affected commit or release, platform, expected behavior, observed impact and steps to reproduce with fictional sessions. Do not send live profiles, credentials, personal addresses, database files, real session IDs, launch records, raw command output or screenshots of private work. If credentials have been exposed, revoke them with the issuer before sharing a report.

## Scope

Reports about the current main branch and the latest release are welcome. In particular, report unintended reads outside the configured profile, data sent off-device by the viewer, execution of session text, unsafe handling of launch records, unexpected writes or private data in build artifacts.

The desktop viewer displays local data that may itself contain sensitive text. The optional CLI launcher starts the user's installed `codex2` and forwards its input and output. The CLI has its own configuration and network behavior. See [data boundaries](docs/SECURITY.md).

## Сообщить о проблеме

Если доступна [приватная форма GitHub](https://github.com/Mindik/agent-trace/security/advisories/new), используй её. Иначе свяжись с автором по уже известному личному каналу или запроси в issue только способ приватной связи. Не публикуй подробности уязвимости. Для воспроизведения укажи версию, платформу и шаги на вымышленных данных. Не присылай реальные профили, сообщения, пути к личным каталогам, идентификаторы сессий, токены и полные журналы.
