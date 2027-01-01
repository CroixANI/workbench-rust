# workbench-rust

## Проверки перед pull request
```
cargo build                            # без предупреждений
cargo test
for f in ui/*.js; do node --check "$f"; done
```

Сквозная проверка `checks/e2e_tasks.py` тратит подписку Claude — запускать только по просьбе владельца.
Контекст проекта и решения владельца — в `CLAUDE.md`.

## Правила для агентов
- Изменения только через отдельную ветку и pull request.
- Не сливать pull request, не включать auto-merge, не использовать --admin.
- Не коммитить секреты, токены и .env.
