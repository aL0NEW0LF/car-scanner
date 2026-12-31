import { renderMarkdown } from '#lib/server/markdown.js';
import type { PageServerLoad } from './$types';

const EXAMPLE = `
\`\`\`kotlin
val transport = SimulatedElm327(DemoScenario.IBIZA_RUNNING)

ObdClient(transport).use { client ->
    val info = client.connect()
    println("\${info.adapterVersion}, \${info.protocol}")

    val rpm = client.readPid(0x0C)
    println("\${rpm.name}: \${rpm.text} \${rpm.unit}")

    val codes = client.readTroubleCodes()
    codes.stored.forEach { println(DtcDescriptions.describe(it)) }
}
\`\`\`
`;

export const load: PageServerLoad = () => ({ code: renderMarkdown(EXAMPLE, 'website').html });
