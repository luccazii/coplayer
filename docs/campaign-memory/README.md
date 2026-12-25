# Campaign memory implementation plan

A player sends an economy screenshot, asks for a summary, then asks about an iron price that never appeared in the answer. Coplayer should read the original image. When a later screenshot shows a different price, the player should be able to compare both observations. A new chat in the campaign should know the player's goals without receiving the original conversation or screenshots.

At the planning baseline (`0f0575a`), [message preparation](../../src-tauri/src/storage/messages.rs) selects one completed exchange, truncates the reply to 4,000 characters and sends only current attachments. SQLite already links messages, analyses and attachments. Reuse those links for chat history. Durable campaign facts require separate storage.

## Delivery order

All phases are planned. These IDs organize work within the [implementation plan](../implementation-plan.md). They preserve its prerequisites and outstanding acceptance checks. Track implementation and acceptance separately. Record evidence in the implementation plan before marking the corresponding acceptance criteria complete.

| Phase | Deliverable | Depends on | Roadmap alignment |
| --- | --- | --- | --- |
| [M1](01-conversation.md) | Recent complete exchanges within a token budget | Existing 1.3 send path | 1.3 follow-up |
| [M2](02-captures.md) | Automatic visual follow-ups in the same chat | M1 | 1.3 follow-up |
| [M3](03-analysis.md) | One subscription request for a reply and proposed changes | M2 and roadmap 1.4, 2.1 | 2.2 foundation |
| [M4](04-storage.md) | Validated local facts, goals and confirmations | M3 | 2.2 |
| [M5](05-retrieval.md) | Selective context across chats in one campaign | M4 and 2.2 | 2.3 |
| [M6](06-panel.md) | Compact summary, expanded memory and corrections | M5 | 2.3 summary, then 2.4 corrections |

## Boundaries and verification

- Rust owns selection, validation and SQLite writes. Provider adapters translate requests and responses. Vue renders the resulting state and collects player choices in Brazilian Portuguese.
- Start with Victoria 3. Keep common campaign fields independent of game-specific indicators. Other games and additional providers remain future work.
- Use an explicit send for each analysis. Keep local campaign names, credentials, unrelated chats and other campaigns out of provider input. Never upload historical material as a background task.
- Follow the [product rules](../product-decisions.md), [acceptance scenarios](../acceptance-criteria.md) and [core contracts](../core-contracts.md). Update the affected contracts with each implementation. Preserve the original 1.3 verification record.
- **Open decision for M3.** Choose between streaming readable reply text and showing progress until the complete reply is available. Memory always waits for terminal success.

## Validation timing

The orchestrator decides which checks to run and when, based on the changes, risk and available integration points. **Validation is not required after every phase.** Group checks across phases when useful. For example, a single native session can cover M1 and M2. Record deferred checks as pending and distinguish implementation progress from verified acceptance.

Available checks include `npm run build`, `npm run check:rust`, `npm run test:rust`, relevant frontend tests, `git diff --check` and `npm run build:desktop` for desktop changes. Verify native flows in the macOS app using synthetic fixtures and the real subscription before claiming those capabilities. Record observed outcomes without committing local data.
