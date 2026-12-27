# Workflow — Protocolo de Execução por Marco

Este arquivo define **como** cada tarefa é executada. O *o quê* está em `build-plan.md`; o *estado*
está em `progress-tracker.md`. Se os três divergirem, este arquivo perde: plano e tracker mandam.

## Três unidades, não uma

Confundir as três é o que faz uma sessão de quatro horas terminar com três tarefas pela metade.

| Unidade | Tamanho | Fecha com |
| --- | --- | --- |
| **Tarefa** | 1 commit, ~50–200 linhas | `cargo test --all` verde + tracker marcado |
| **Sessão** | 3–5 tarefas | `/remember save` |
| **Marco** | 8–12 tarefas | `review` + gate de skill + `memory.md` |

Uma sessão não atravessa marcos. Um commit não contém duas tarefas.

## Fronteira de tarefa

**Uma tarefa existe se, ao terminar, `cargo test --all` passa e o binário roda.**

Corolário: tarefa que não compila sozinha não é tarefa — é metade de outra. Foi por isso que
`exec.rs`, `process_group`, `killpg`, `taskkill` e o registro de filhos viraram commits separados
mas *ordenados*: cada um compila, o comportamento aparece progressivamente.

Regras de corte:

- **Dependência de compilação** → mesma tarefa ou tarefa anterior. Nunca "vou consertar depois".
- **Uma tool por tarefa.** `fs_read` e `fs_write` são dois commits, não um.
- **Código + teste no mesmo commit.** Teste em commit seguinte é teste que não existe.
- **Config e docs** podem ser tarefa própria (classe A) porque não têm comportamento.
- **Verificação no dispositivo** é sempre tarefa própria (classe E), nunca "junto com".

## Classes de tarefa e gate

O gate é proporcional. Rodar `security-review` 46 vezes treina o revisor a ignorar o resultado.

| Classe | O que é | Gate obrigatório |
| --- | --- | --- |
| **A — mecânica** | `Cargo.toml`, campo de config, exemplo de YAML, README | `cargo check` + `fmt`. Nenhuma skill. |
| **B — código com teste** | Função pura, tool read-only, loop, parse | Teste no commit. `rust-testing` ao escrever teste de processo/async. |
| **C — superfície de risco** | Spawn, sinal, path, `shell`, `fs_write`/`fs_rm`, gate de aprovação | B + `security-review quick` **no diff da tarefa**. `safe-process-signals` se tocar processo. |
| **D — costura estrutural** | Registro de tools, `ToolCall::eval`, `agent_turn` | `improve-codebase-architecture` **antes** de escrever código, não depois. |
| **E — dispositivo** | Verificação no tablet | Script/manual no S12Plus + `termux-environment`. Não substituível por teste local. |

`review` e `security-review full` **não** são por tarefa. São Fluxo C, uma vez por marco.

---

## Fluxo A — Abertura de sessão

```
A1. /remember restore
    → lê memory.md. Se não existir, parte do progress-tracker.

A2. Ler o marco corrente
    → build-plan.md § marcos (só o marco atual) + task ⬜ de menor número.

A3. Declarar a fila da sessão
    → "hoje: 1.2, 1.3, 1.4. Para até 3 tarefas verdes."
    → tarefas não previstas na fila NÃO entram, mesmo que apareçam no caminho.

A4. (só na 1ª sessão do marco, e só se o marco criar costura nova)
    → M1: não precisa
    → M2: improve-codebase-architecture  (ToolCall::eval)
    → M3: improve-codebase-architecture  (agent_turn)
    → M4: não precisa

A5. Marcar a 1ª tarefa in_progress no progress-tracker.

A6. PARAR e confirmar a fila com o humano antes de escrever código.
    Fila aprovada é contrato; escopo descoberto no meio vira tarefa nova, não desvio.
```

## Fluxo B — Ciclo de tarefa (repete 3–5× por sessão)

```
B1. Critério de aceite em 1–3 linhas, antes de tocar código.
    "abort → killpg TERM; 2s; KILL; neto de `sh -c 'sleep 30 & wait'` morre"

B2. Ler só o que a tarefa toca (view/grep/usages). Não reler o repositório.

B3. Implementar o mínimo que satisfaz o aceite.
    ponytail rung 1–6. ultra se tocar exec.rs, agent.rs ou dependência.

B4. Escrever o teste no mesmo passo da implementação.
    · processo  → rust-testing: Notify/canal, nunca sleep; timeout externo
    · sinal     → safe-process-signals: identidade do PID antes do kill
    · path      → $TMPDIR e $PREFIX/bin/sh; nunca /tmp nem /bin/sh

B5. Verificar (delegado).
    → agente `task` roda `cargo test`/`cargo clippy` e devolve só a falha.
    Contexto do marco não paga o custo de 30k linhas de saída.

B6. Vermelho? Corrigir dentro da tarefa. Não avançar com teste pendente.

B7. Gate da classe (tabela acima). Classe C: security-review quick no diff.

B8. Ler o próprio diff (git diff) com olho de revisor. 30 segundos, não skill.

B9. Commit "M<n>: <verbo no imperativo>" + tarefa ✅ no tracker.
    Um commit por tarefa. Se a sessão acabar aqui, nada fica pela metade.
    Logo em seguida: `/remember save` → commit "M<n>: save memory" (só `memory.md`).
    Fazer sempre, mesmo com a fila no meio.

B10. Próxima tarefa da fila — ou encerrar a sessão. Nunca no meio de B3–B6.
```

## Fluxo C — Fechamento de marco

```
C1. Gate completo: fmt --check, clippy -D warnings, test --all (visível, não delegado).

C2. /review — 3 camadas contra build-plan.md e architecture.md.

C3. security-review (obrigatório em M2; nos demais só se houve superfície de risco).
    tradução das 5 categorias: AGENTS.md § "Skills e gates de processo".

C4. Achados → tarefas novas (classe B ou C), cada correção um commit próprio.
    Não corrigir em silêncio dentro do commit de fechamento.

C5. Flipar ✅ no tracker. Só com gate verde e árvore limpa.

C6. Se o plano divergiu do feito: uma linha em build-plan.md. Não reescrever o documento.

C7. /remember save → memory.md.

C8. Commit final "M<n>: close milestone" (só docs/tracker se não houver código pendente).
```

---

## Anti-padrões proibidos

| Antipadrão | Por que quebra |
| --- | --- |
| Implementar antes de declarar a fila (pular A3/A6) | Sessão vira exploração; nada fecha |
| Tarefa sem teste "porque o teste vem depois" | Depois nunca vem; o commit seguinte esconde a regressão |
| `review` por tarefa | Ruído; o revisor para de ler |
| Duas tarefas no mesmo commit "são pequenas" | Quebra bisseção e `git revert` cirúrgico |
| Marcar tracker no fim da sessão | O tracker vira ficção no primeiro timeout |
| Sessão terminando em B3–B6 | Próxima sessão recomeça do zero |
| `security-review` sem olhar o diff da tarefa | Vira carimbo; acha só o genérico |

## O que o fluxo NÃO automatiza

- Julgamento de risco de tool (o gate garante que passou por `decide()`; a política é humana).
- `review` e `security-review`: são leitura de diff, não runner.
- Assert de terminal em raw mode: frágil em Termux/kitty; validação é humana, uma vez.
- Escrita de `build-plan.md`/`architecture.md`: consequência de C6, não redação nova.
