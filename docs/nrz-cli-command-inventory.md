# Инвентаризация команд nrz-cli

Начальная инвентаризация выполнена 14 июля 2026 года. Команды доступа и связанные изменения проверены 28 декабря 2026 года.

Проверено по текущему коду и help текущего debug-бинаря:

- `src/cli/mod.rs` - верхнеуровневый `Command` enum и глобальные флаги.
- `src/main.rs` - dispatch всех команд в handlers.
- `src/cli/*` и профильные modules (`deploy`, `build`, `dev`, `init`, `auth`).
- Endpoint-контракты входят в `api/openapi.json`; HTTP fixtures проверяют generated SDK и handlers.
- `cargo build --quiet`.
- `target/debug/nrz --help` и help для основных вложенных команд.

Live API-команды не выполнялись. Это статический разбор текущей CLI-поверхности и handlers, не проверка доступности backend endpoints.

## Схема команд

```mermaid
mindmap
  root((nrz))
    Project
      init
      link
      projects
        list
        create
        info
        update
        delete
      fork
        plan
        create
        show
        update
        retain
        delete
        usage
        policy
          show
          set
          disable
      config
        explain
      detect
    Runtime
      dev
      build
      deploy
      deploy-set
      publish
      context
        show
        use
        clear
      deployments
      logs
      rollback
    Data
      db
        list
        create
        info
        delete
        start
        stop
        connection
        query
        branches
        config
        schema
      kv
        get
        set
        delete
        list
        clear
      env
        list
        set
        delete
        validate
        exec
    Edge
      domains
        list
        add
        remove
        verify
      functions
        check
    Account
      login
      access
        catalog
        permissions
        validate
        plan
        apply
        check
        explain
        request
        approvals
        approve
        cancel
      whoami
      logout
      workspace
        list
        switch
      upgrade
```

## Глобальный контракт

Все команды принимают глобальные флаги:

| Флаг / env | Что делает |
| --- | --- |
| `--json`, `NRZ_JSON` | Машинный режим. Основной результат идет JSON-объектом в stdout, progress/status в JSON-mode пишется structured JSON lines в stderr. |
| `--human`, `NRZ_HUMAN` | Принудительно включает human output и подавляет auto-JSON. |
| `--token`, `NRZ_TOKEN` | Явный API token. |
| `--workspace`, `NRZ_WORKSPACE` | Workspace slug для выбора сохраненного токена/контекста. |

Важный runtime нюанс: если stdout не TTY, CLI сам включает JSON mode, если не передан `--human`.

Platform execution context выбирается единообразно:

| Команда | `--environment` / `NRZ_ENVIRONMENT` |
| --- | --- |
| `nrz deploy` | Точный Environment для admission и неизменяемого deployment snapshot. |
| `nrz dev` | Точный Environment для локальной материализации; `--local` явно отключает platform config. |
| `nrz env ...` | Окружение выбранного Service. Для записи или удаления его значения по умолчанию укажите `--all`. |
| `nrz rules pull/publish/status` | Точный Environment для чтения и публикации Edge Rules. |
| `nrz functions invoke` | Точный Environment с активной Function revision. |
| `nrz domains add` | Точный Environment для нового hostname binding. |

Приоритет: explicit flag → `NRZ_ENVIRONMENT` → gitignored
`.onreza/environment.json`. `nrz context use <environment>` сохраняет выбор для
checkout. Legacy `--env`/`NRZ_ENV` остался только у локального KV namespace.

Admission `deploy` передаёт `expectedContext` с разрешёнными Product, Service, Source,
ProductEnvironment, Workspace Environment и workspace binding generation. Если
канонический target изменился, ответ `409 CONFLICT` завершает команду до сборки;
повторный запуск заново разрешает context.
После admission server-origin build settings обновляются из frozen runner snapshot.
Явные CLI/onreza.toml overrides и локальный выбор DIR/`--app` сохраняют приоритет.
В связанном проекте `deploy --dry` читает текущие настройки Service, выбранного
через `--service-id` или сохранённый context. Admission и frozen runner snapshot
используются при обычном деплое.

## Верхнеуровневые команды

| Команда | Что умеет сейчас | Ключевые флаги / особенности |
| --- | --- | --- |
| `nrz doctor --network` | Проверяет доступность API и маршрутов до Edge без публикации. | `--project-id`, `--node`, [поля отчёта](source-network.md). |
| `nrz connect` | Показывает пассивный HTTP через локальный адрес сеанса. | Приглашение от `nrz dev --share` через stdin или `--invitation-file`, для закрытого сервиса [`private`](../examples/private-http/README.md). |
| `nrz dev [DIR]` | Материализует выбранный Environment snapshot и запускает локальный dev server с ONREZA bootstrap и KV/context emulator. | `--environment`, `--local`, `--alias`, `--command`, `--port`, `--inspect`, `--inspect-brk`, `--db-branch`. `--local` — единственный local-only путь. |
| `nrz build [DIR]` | Находит output dir, валидирует `.onreza/manifest.json` или генерирует manifest для supported static/SSR outputs. | `--skip-validation`. |
| `nrz deploy [DIR]` | До сборки выполняет admission, получает неизменяемый Environment snapshot, затем запускает install/build с ним, загружает source/functions и отслеживает live status. Каждый Function entrypoint до publish загружается точным подписанным STABLE runtime; `--dry` выполняет тот же preflight. | `--environment`; `--prod` — compatibility selector для Environment `production` и конфликтует с `--environment`. Также: `--project-id`, `--service-id` для точного Service, `--dry`, `--verify`, `--skip-build`, `--skip-install`, `--build-command`, `--skip-env-check`, `--compute static|process`, `--health-check-path`, `--app` (`--filter` alias). Internal runner resume скрыт из help. |
| `nrz context ...` | Сохраняет выбор окружения и сервиса для checkout. | `use <ENVIRONMENT> [--service <UUID>]`, `show`, `clear`. |
| `nrz detect [DIR]` | Определяет framework, package manager, runtime/build metadata, monorepo packages. | `--slug-only`, `--save`. Internal remote-detection flags `--stdin` и `--needed-files` скрыты из help. |
| `nrz config explain [DIR]` | Показывает effective build/deploy config с учетом root/app config, CLI override и server project settings. | `--app` (`--filter` alias), `--project-id`, `--service-id`, `--local`. Без `--local` при наличии project id пытается fetch server settings. |
| `nrz init` | Создает local scaffold (`onreza.toml`, `.onreza/`, `.gitignore`) и опционально создает/линкует platform project. | `--name`, `--skip-detection`, `--create`, `--project-id`, `--local`. В JSON/non-interactive без `--create/--project-id` остается local-only. |
| `nrz link [DIR]` | Линкует текущую директорию к platform project и обновляет `onreza.toml`. | `--project-id`; в JSON mode обязателен, иначе interactive selection. |
| `nrz deployments` | Список deployments проекта. | `--limit` (1..100, default 10), `--project-id`. |
| `nrz deployments --id <DEPLOYMENT_UUID>` | Публикация, сохранение в S3, потеря копии и пересборка, активация, ID доступного для отмены отката, фактическая версия и поздний возврат с причинами. | `--json`. Требуется право `deployments.read` на проект. |
| `nrz logs` | Журналы исполнения с правом `logs.read`. Для ключа на один деплой передайте оба идентификатора. Для непрерывного чтения с согласованием нужен временный доступ. | `--follow` (`-f`), `--deployment-id`, `--project-id`, `--limit` (1..1000, default 50), `--search`. |
| `nrz deploy-set` | Принимает один выбранный набор Services и ждёт переключение полного состава; остальные Services сохраняют exact accepted references. | `--project-id`, `--environment`, `--all` либо повторяемый `--service-id`; повторяемый `--local SERVICE_ID=PATH` для локальных Sources, `--expected-generation`, `--idempotency-key`. Receipt в `.onreza/deployment-sets` сохраняет первоначальный запрос для unknown-outcome retry. |
| `nrz fork --product-id <UUID> ...` | Планирует и создаёт копию работающего Product, читает состояние и стоимость, обновляет Services, продлевает срок и запускает очистку; управляет PR policy точного Source. При `PREPARING` и `SERVICE_ACCESS` показывает недостающие назначения `kaiki.roles.use` из `operation.pendingServiceAccess` в пределах видимости. При `reapprovalRequired` предлагает пересмотреть и сохранить политику. При `approvalWindowRequired` сообщает о необходимости временного доступа для действий Git-копии. При `hidden: true` могут отсутствовать `pullRequest` и `headSha` в `runs`. | `plan/create/update --spec <JSON>`; `show/usage/retain/delete <FORK_ID>`; `retain --expires-at <UTC>`; `delete --force` для non-interactive/JSON; `policy <SOURCE_ID> show/set --spec/disable --expected-generation`. |
| `nrz publish` | Предварительно проверяет или публикует выбранные Services из точного протестированного состава в целевое окружение. | `--target-environment`, `--source-environment`, `--source-composition`, повторяемый `--service`; `--preview` либо UUIDv7 `--idempotency-key`; `--confirmations <JSON>` передаёт точные подтверждения замен из preview. Preview несовместим с ключом и подтверждениями. |
| `nrz rollback` | Восстанавливает один Service или весь сохранённый состав Environment. | `--release-id` выбирает выпуск одного Service, `--composition-id` — полный состав. Сервер отклонит ID другого вида. Список доступен через `--list`. Параметры контекста — `--environment`, `--project-id`, `--service-id`, `--dir`; для `--list` paired cursors `--before-created-at`/`--before-release-id` и `--before-composition-created-at`/`--before-composition-id`. По умолчанию ждёт финального наблюдения текущего rollout; `--finish-observation-early` завершает это наблюдение раньше для этой операции, сохраняя grace и drain. Операция асинхронна; фактический active определяется Edge receipt. |
| `nrz functions check [DIR]` | Загружает Functions через точный STABLE runtime и проверяет `onreza.rules.toml`. | Runtime скачивается в пользовательский cache при первом Function-check; ошибка `ONREZA_FUNCTIONS_NOT_FOUND`, если нет function entries и rules-файла. |
| `nrz kv-v2 ...` | Удалённые KV Stores, ветки, данные веток и привязка `ctx.kv` к окружению. | `regions`, `stores`, `branches`, `attachments`, `data`. Использует общие `--workspace` и `--token`. |
| `nrz kv ...` | Локальный KV store для dev/emulator state. | Не ходит в API. Хранилище: `.onreza/data/kv.<env>.json` от текущей директории; default env namespace `development`. |
| `nrz db ...` | Управление PostgreSQL через API Kaiki. Для выбранного проекта CLI учитывает доступные исполнителю базы проекта и подключения из `projectAttachments`. | `query` и `schema` отправляют SQL в API с проверкой `kaiki.sql.execute` на выбранной ветке. URI с реквизитами запрашивает отдельная команда `db connection`. Можно указать ID базы. Для поиска по имени, конфигурации или автоматического выбора нужно единственное совпадение в Workspace или проекте. Git ref и имя ветки не определяют привязку. |
| `nrz env ...` | Безопасное управление platform env vars, проверка и запуск команд с материализованным snapshot. | `--project-id` global внутри группы; точный context выбирается через `--environment`/`NRZ_ENVIRONMENT`/`nrz context`. Dotenv pull/push отсутствуют. |
| `nrz domains ...` | Custom domain hostnames проекта через workspace-domain API. | `--project-id` global внутри `domains`; `add --environment` использует единый execution-context resolver и создает/переиспользует workspace domain zone. |
| `nrz services ...` | Список Services/Sources, создание отдельного CLI или Git Source, создание/редактирование точного Service и асинхронное удаление с сохранением Product DB/KV. | `list`, `create-source`, `create`, `update <SERVICE_ID>`, `delete <SERVICE_ID>`; `--project-id`, для Git Source — `--git-url`, optional `--git-connection-id`; для configure — `--name`, `--source-id`, `--source-ref`, `--root-directory`; при создании также `--framework`, `--package-manager`, `--install-command`, `--build-command`, `--output-directory`. |
| `nrz services concurrency <SERVICE_ID>` | Показать или изменить разрешение на одновременную работу экземпляров одного сервиса при замене. | Обязателен `--project-id <PROJECT_ID>`. Без `--allow` команда только читает настройку. Для изменения укажите `--allow true` или `--allow false`. |
| `nrz endpoints ...` | Сеть, exports/imports и фактический applied state точного Service+layer. | Обязательны `--project-id`, `--service-id`, `--environment-id`; `list`, `export <LAYER>`, `import <LAYER>`, `network <LAYER> --file`, `exposure <LAYER> public|private`. Mutations используют `--expected-generation`; grant import требует оба Product права, `--revoke` отзывает свой существующий импорт по его generation. |
| `nrz projects ...` | CRUD projects через API. | `create --link` также пишет `onreza.toml` в cwd. |
| `nrz access ...` | Каталог, свои права на проект через `permissions --project-id UUID`, проверка и объяснение прав, план KDL, применение, запрос временного доступа через `request` и согласование. | Для повтора apply сохраняются документ, digest и UUID запроса. |
| `nrz access approvals` | Показывает до 50 заявок на странице, статус каждой, сроки и наличие вашего голоса. | Если ответ содержит `nextCursor`, передайте его в `--cursor UUID` для следующей страницы. |
| `nrz access approvals ID` | Открывает заявку с условиями, последствиями и планом изменения прав, если он есть. | После проверки передайте `digest` этой заявки в `nrz access approve ID --digest DIGEST` или `nrz access cancel ID --digest DIGEST`. Совмещать ID и `--cursor` нельзя. |
| `nrz login` | Вход с выбором `--full`, `--preset`, `--role` или `--allow` и необязательным сроком `--expires-in` либо сохранение готового ключа. | Если передан `--token`, валидирует `/v1/user`, получает привязанный Workspace через `/v1/workspaces/` и сохраняет контекст под его slug. |
| `nrz whoami` | Показывает текущего user и workspace context. | Требует token/workspace context. |
| `nrz logout` | Удаляет saved credentials. | `--all` чистит все workspaces; без `--all` удаляет выбранный/default workspace. |
| `nrz workspace ...` | Список сохранённых Workspace, смена текущего и возобновление работы приостановленного HOBBY. | Для возобновления требуется вход через `nrz login` и право управлять проектами. |
| `nrz upgrade` | Self-update из GitHub releases `onreza/nrz-cli`. | `--force`, `--version`, `--channel stable|beta`. |

В успешном выводе `nrz deploy-set --json` поле `environmentId` содержит UUID
выбранного Environment, `status` — результат ожидания активации, а `receipt` —
путь к сохранённому запросу. Поле `operation` сохраняет ответ приёма для данного
вызова. Вложенные статусы отражают момент этого ответа и могут показывать
`PENDING` или `BUILDING`, когда итоговый `status` уже `live`.

В `services create` и `services update` флаги `--source-ref` и `--root-directory`
необязательны и передаются только при явном указании. При создании обязательны `--name` и
`--source-id`. Сервер выбирает основную ветку Git Source (для CLI Source — `main`)
и корень `.`. При обновлении укажите хотя бы одно изменяемое поле. Для имени
требуется `services.update`, для источника, ветки и корня — `projects.source.write`.
Пропущенные поля сохраняют текущие значения сервиса.

Разрешение `services concurrency` действует во всех окружениях сервиса.
По умолчанию экземпляры заменяются последовательно. Включайте параллельный
запуск только для приложений, где несколько экземпляров могут одновременно
обрабатывать запросы, фоновые задания и очереди. Обычный `nrz deploy` сохраняет
выбор. В режиме `--json` команда возвращает `projectId`, `serviceId`,
сохранённое значение `allowConcurrentInstances` и `concurrencyPolicyApplied`.
Пока исполнители применяют политику, последнее поле равно `false`. Повторите
команду без `--allow`, чтобы проверить статус. Значение `true` подтверждает
применение политики всеми активными исполнителями. Завершение уже запущенных
экземпляров отслеживается отдельно. Если платформа не подтверждает сохранённое
значение, команда завершается с ошибкой.

## DB subcommands

Команды создания, удаления, запуска и остановки возвращают квитанцию операции.
`pending` и `running` подтверждают приём команды. Завершение подтверждает
`succeeded`. Для ожидания используйте `db create --wait` или `db operation
<OPERATION_ID> --database <DATABASE_UUID> --wait`.

| Команда | Назначение | Опции |
| --- | --- | --- |
| `nrz db list` | Список managed databases workspace; выбранный Product сужает список. | `--project-id`, `--search`, `--limit` от 1 до 200. Для продолжения передайте `next` через `--cursor`. |
| `nrz db create` | Создает самостоятельную managed DB без неявного app binding. | `--name`, `--cu-size`, `--pg-version <major>`, `--wait`, `--idempotency-key <UUIDv7>`. Приложение подключается отдельным `db config`. |
| `nrz db info [DATABASE]` | Детали DB. | DB можно указать ID/name; иначе auto-resolve. |
| `nrz db delete <DATABASE>` | Удаляет DB. | `--force` для non-interactive/JSON. |
| `nrz db start [DATABASE]` | Запускает stopped DB. | DB optional, auto-resolve требует единственного подходящего ресурса в выбранном scope. |
| `nrz db stop [DATABASE]` | Останавливает running DB. | DB optional, auto-resolve требует единственного подходящего ресурса в выбранном scope. |
| `nrz db operation <OPERATION_ID>` | Читает durable operation, в том числе после удаления DB. | `--database <UUID>` или сохранённый `[db].database`; `--wait` ждёт терминального статуса. |
| `nrz db connection [DATABASE]` | Печатает connection string. | `--user-id` для дополнительной роли, `--branch` для имени или UUID, `--branch-id` для точного ID провайдера, `--mode direct` или `--mode pooled` для выбора адреса. По умолчанию действует рекомендация провайдера. |
| `nrz db query [SQL]` | Выполняет SQL через API Kaiki с разрешением `kaiki.sql.execute` на выбранной ветке. | `--database`, `--file`, `--branch`, `--branch-id`. При отсутствии SQL и file читает stdin. |
| `nrz db branches [list]` | Список branches. | `--database`; subcommand optional, отсутствие subcommand = `list`. |
| `nrz db branches create <NAME>` | Создает branch. | `--database`, `--idempotency-key <UUIDv7>`. |
| `nrz db branches delete [BRANCH]` | Удаляет ветку. | `--database`, укажите имя или UUID позиционно либо точный ID через `--branch-id`. |
| `nrz db branches connection [BRANCH]` | Печатает URI ветки по имени или UUID. | `--database`, `--branch-id` вместо позиционного аргумента для точного ID, `--user-id` для дополнительной роли, `--mode direct` или `--mode pooled`. |
| `nrz db users <DATABASE> --branch-id <BRANCH>` | Список ролей PostgreSQL выбранной ветки без паролей. | Нужно действие `kaiki.users.read`. Чтение может потребовать согласования. |
| `nrz db targets <DATABASE>` | Запрашивает только выбранный проект и показывает все доступные сочетания сервиса, окружений и ветки БД для подключения. | Укажите приложение через `--project-id` или `nrz link`. В `--json` возвращает `databaseId`, `projectId` и массив `targets` с четырьмя ID для `nrz db config`. Флаг `canListUsers` относится к конкретной ветке. |
| `nrz db config [DATABASE]` | Показывает все Service bindings выбранного Product или создаёт/меняет один точный binding. | Для изменения обязательны `--service-id`, `--product-environment-id`, `--owner-product-environment-id`, `--provider-branch-id`. Для дополнительной роли ветки, в том числе в другом проекте того же окружения Workspace, укажите `--user-id`, для перехода на основную роль — `--primary-role`. Для настройки используйте `--auto-inject`, `--env-var`, `--functions-default`. Для привязок доступен `--mode direct` или `--mode pooled`. |
| `nrz db schema [DATABASE]` | Читает описание таблиц и столбцов схемы `public` одним запросом SQL через API Kaiki. | `--branch` либо `--branch-id`. |

Для миграций, LISTEN и сессионных блокировок используйте direct. В режиме pooled серверное соединение закреплено на время транзакции. При отсутствии pooled явный запрос завершается ошибкой. Команды `query` и `schema` используют direct.

Текущее DB-семейство - managed PostgreSQL. Старые D1/SQLite migration команды в текущем CLI отсутствуют.

## Env subcommands

Укажите Service через `--service <UUID>` или сохраните его командой
`nrz context use <environment> --service <UUID>`. Единственный Service
выбирается автоматически.

| Команда | Назначение | Опции |
| --- | --- | --- |
| `nrz env list` | Показывает переменные выбранного Service. Значения секретов скрыты. | В выбранном окружении учитываются его переопределения. |
| `nrz env set <KEY>` | Записывает значение по умолчанию (`--all`) или переопределение для окружения. | `--environment <name-or-id>`, `--value` для plain, `--stdin` или `--from-file` для secret. Категорию задаёт `--secret`, `--plain` или `[env.declarations]`. Для записи требуется `env.write`, для `--change-category` дополнительно `env.protect`. |
| `nrz env delete <KEY>` | Удаляет значение в выбранной области одного Service. | `--all` удаляет default и сохраняет overrides. Удаление override в `--environment <name-or-id>` открывает унаследованное значение, если оно задано. Для автоматизации используйте `--yes`. |
| `nrz env validate` | Материализует один context и сверяет key set с `[env.declarations]`. | Значения не выводятся; missing required vars возвращают ошибку. |
| `nrz env exec -- <COMMAND>` | Запускает процесс с одним materialized Environment snapshot. | Private CLI credentials удаляются из child environment. |

## Project/account subcommands

| Команда | Назначение | Опции |
| --- | --- | --- |
| `nrz projects list` | Список projects. | `--limit` (1..100, default 20). |
| `nrz projects create --name <NAME>` | Создает project. | `--display-name`, `--git-url`, `--branch`, `--framework`, `--package-manager`, `--install-command`, `--build-command`, `--output-directory`, `--link`. Пропущенная branch выбирается по основной ветке репозитория. |
| `nrz projects info <ID>` | Детали Product и список его окружений с именами, типами и ID, включая Product без приложения. | `--service-id` выбирает приложение в multi-Service Product. JSON содержит `environments`; пустой список показывается явно. App-поля без выбранного Service возвращаются как `null`; app settings commands требуют приложение и возвращают `APPLICATION_SERVICE_REQUIRED`. |
| `nrz projects update <ID>` | Обновляет project settings. | `--service-id`, `--display-name`, `--git-url`, `--branch`, `--framework`, `--package-manager`, `--install-command`, `--build-command`, `--output-directory`, `--root-directory`, `--node-version`. Без полей падает. |
| `nrz projects delete <ID>` | Удаляет project. | `--force` для non-interactive/JSON. |
| `nrz workspace list` | Список локально сохраненных workspaces. | Local config only. |
| `nrz workspace switch <SLUG>` | Меняет default workspace. | Local config only. |
| `nrz workspace resume` | Возобновляет работу HOBBY после приостановки за неактивность. | `--workspace <SLUG>`, `--force` для подтверждения вне терминала или с `--json`. |

## Domains, KV, Functions

| Команда | Назначение | Опции |
| --- | --- | --- |
| `nrz domains address-changes` | Сроки смены DNS, уходящие значения и рекомендуемые записи текущей команды. | Без идентификатора проекта. |
| `nrz domains zones` | Доступные зоны DNS в текущей команде. | `--search`, `--cursor`, `--limit` от 1 до 200. Продолжение по значению `next`. |
| `nrz domains list` | Список custom domain hostnames проекта из workspace-domain projection. | `--project-id`. |
| `nrz domains add <DOMAIN>` | Привязывает hostname к Service в environment через workspace-domain API. | `--service-id` обязателен для multi-Service Product; `--environment` либо `NRZ_ENVIRONMENT` или repository context, без implicit production fallback. |
| `nrz domains remove <DOMAIN_ID>` | Удаляет hostname binding. | `--project-id`. |
| `nrz domains verify <DOMAIN_ID>` | Запускает verify/check parent workspace domain zone для hostname binding. | `--project-id`. |
| `nrz kv get <KEY>` | Читает local KV value. | `--env`; expired values считаются отсутствующими. |
| `nrz kv set <KEY> <VALUE>` | Пишет local KV value. | `--env`, `--ttl`, default `0` без expiry. |
| `nrz kv delete <KEY>` | Удаляет local KV key. | `--env`. |
| `nrz kv list` | Список local KV keys. | `--env`, `--prefix`, `--limit` (default 100). |
| `nrz kv clear` | Удаляет весь local KV файл выбранного env namespace. | `--env`, `--force` обязателен для реальной очистки. |
| `nrz kv-v2 regions` | Доступные регионы для Store или пустой branch. | `--store <UUID>` ограничивает выбор совместимыми регионами Store. |
| `nrz kv-v2 stores list/create/info/delete` | Управляет remote Stores и основной branch. | `list --after <UUID> --limit <1..100>`; `create <NAME> --region <ID> [--id <UUID>] [--main-branch-id <UUID>] [--batch-window-ms <MS>]`; `info/delete <UUID>`, для non-interactive delete обязателен `--force`. |
| `nrz kv-v2 branches --store <UUID> ...` | Список, пустая branch, info, retirement, CoW fork и batching. | `list --after <UUID> --limit <1..100>`; `create <NAME> --region <ID> [--id <UUID>] [--batch-window-ms <MS>]`; `info/delete <UUID>`; `fork <SOURCE_UUID> <NAME> [--id <UUID>]`; `batch-window <UUID> <MS>`. Delete требует `--force` в non-interactive. Fork может вернуть `PENDING`; готовность читается через `info`. |
| `nrz kv-v2 attachments get/set/delete` | Читает, назначает и снимает привязку ветки для `ctx.kv` окружения. Снятие сохраняет данные ветки. | Все операции требуют `--project-id <UUID> --environment-id <UUID>`. Для `set` также укажи `--store <UUID> --branch <UUID>`. Для `set` и `delete` передай полную строку ревизии из `get` в `--expected-generation`. Неинтерактивный `delete` требует `--force`. |
| `nrz kv-v2 data --store <UUID> --branch <UUID> ...` | Binary get/put/delete, ограниченный keys scan, flush и stats. `put` по умолчанию сохраняет metadata и срок истечения живой записи в подключаемой ветке. | `get <KEY>`, `put <KEY> <VALUE> [--durable] [--replace [--metadata <JSON object>] [--expires-at <RFC3339>]]`, `delete <KEY> [--durable]`, `keys [--prefix <KEY>] [--after <KEY>] [--limit <1..1024>] [--max-bytes <1..1048576>]`, `flush`, `stats`. `--base64` у get/put/delete/keys задаёт canonical padded base64 входов. Ответы сохраняют wire base64. |
| `nrz functions check [DIR]` | Загружает local Functions точным platform runtime и проверяет rules payload до publish/deploy. | JSON output включает runtime identity, загруженные entrypoints и Edge Rules report. |
| `nrz functions runtime install/status/path` | Управляет локальным cache точного STABLE runtime. | Обычные `functions check` и `deploy` устанавливают runtime автоматически; эти команды нужны для диагностики и offline-подготовки. |
| `nrz functions invoke <NAME>` | Вызывает активную Function revision выбранного Service. | `--service-id` обязателен для multi-Service Product; `--environment` или общий сохранённый context. |
| `nrz rules pull/publish/status` | Читает или публикует user-authored Edge Rules. | `--environment` или общий сохранённый context. |

Для данных, доступных через `ctx.kv`, используй непустые ключи UTF-8 до 512
байт, без glob-шаблонов и зарезервированного суффикса `:meta`. Бинарные
значения поддерживаются через кодирование Functions в пределах лимитов
runtime payload. Store с поддержкой привязки подтверждает `put` и `delete`
после долговременной записи. В прежних Store с байтовыми ключами по умолчанию
подтверждается буферизация. Флаг `--durable` позволяет дождаться долговременной
записи.

Для прежних Store `--durable` ждёт подтверждения сохранения конкретной записи,
а `flush` сохраняет предыдущие принятые в буфер записи. Настройка batching
применяется к веткам прежних Store.
Mutations автоматически не повторяются. `OUTCOME_UNKNOWN` означает, что запись могла
примениться: команда завершается с ошибкой, а решение о повторе принимает caller.
При ошибке создания Store/branch/fork сообщение сохраняет отправленные UUID; ручной
повтор использует те же IDs и неизменный запрос. JSON mode выводит один объект в
stdout, human mode — читаемый JSON в stderr с безопасным отображением терминальных управляющих символов.

## Найденные устаревшие или мертвые упоминания

В текущем `Command` enum и handlers нет неиспользуемых верхнеуровневых clap variants: все варианты из `src/cli/mod.rs` покрыты в `src/main.rs`.

Были найдены устаревшие упоминания команд в документации/skills; в рамках cleanup они удалены или заменены на актуальные команды:

| Упоминание | Где найдено | Статус сейчас |
| --- | --- | --- |
| `nrz db shell` | `README.md`, `docs/onreza-toml.md` | Команды нет в `DbCommand`; упоминания заменены. |
| `nrz db execute` | `README.md`, `skills/nrz-cli-env-db-kv/SKILL.md` | Команды нет; заменено на `nrz db query [SQL]`. |
| `nrz db migrate create/status/apply` | `README.md`, `skills/nrz-cli-env-db-kv/SKILL.md`, `skills/nrz-cli-deploy/SKILL.md` | Команд нет; упоминания удалены. |
| `nrz db migrate ... --remote` | skills | Команд и `--remote` флага нет; упоминания удалены. |
| `nrz db push` | `docs/onreza-toml.md` | Команды нет; упоминание удалено. |
| `nrz db reset --remote` | `skills/nrz-cli-ci-automation/SKILL.md` | Команды и `--remote` флага нет; упоминание удалено. |
| `[deploy].skip_migrations`, `[migrations]`, `[db].default_env` | `docs/onreza-toml.md` | В текущем `src/` не используются; удалены из docs. |
| `nrz env pull/push` | docs/skills/examples | Команды удалены: Server — source of truth, ephemeral локальное использование идет через `nrz env exec`. |

Практический вывод: после cleanup текущая поверхность стала логичнее. Главные оставшиеся продуктовые решения, если они понадобятся позже: нужен ли отдельный интерактивный `db shell`, и нужно ли переносить local KV state из старого `.onreza/data/kv.json` в новый env-scoped файл автоматически.

### Database selection and generated API

New service connections initially grant access only to the service. Enable
or revoke consumer project inheritance for a specific database branch through
`nrz access plan` using `access 1 { sharing "LINK_ID" "enable" }` or `"disable"`.
Look up the link ID and its `enabled` state in `nrz access catalog --json`.

Managed database commands use the generated OpenAPI client. Without an explicit
ID/name or `[db].database`, selection requires a unique auto-inject attachment,
or a unique project attachment when auto-inject is disabled. Ambiguous names or
attachments require an exact ID; response ordering never selects a database for
a mutation. Explicit database and branch UUIDs go directly to the requested endpoint.
For `db query` and `db schema`, use `--branch` for names or UUIDs, and
`--branch-id` for exact opaque IDs. These two commands resolve branch names
on the server before approval. For both connection commands and branch
deletion, use `--branch-id` to skip the branch list for opaque IDs.
Looking up a name requires `kaiki.branches.read`.

`db list` and `db info` report `capabilitiesUnavailable` when compute sizes
cannot be determined. `plan` can be null. Service connection settings come
from `projectAttachments`. `db connection` preserves the selected URI without
adding credentials when the platform stores no password for this role.
A shared primary password is marked `familyCredential: true` in connection
responses, branches and binding targets, and `mainBranchFamilyCredential: true`
in database details. Its use for a new service or disclosure requires
database-wide `kaiki.credentials.read` and the approvals for all branches
that share the password. An additional user selected by `--user-id` requires
`kaiki.users.read` and `kaiki.users.reveal` to read its connection string.

When the credential GET returns HTTP 503 with `POSTGRES_ROUTE_PENDING`,
`db connection` reports the wait on stderr and
retries that GET for the same branch, role and mode until the route is ready, another
error occurs or you cancel the command. The CLI respects the server's retry
delay and waits at least one second between attempts. It never replays SQL.
Set an external deadline in automation if you need to bound the wait.

`db query` and `db schema` require `kaiki.sql.execute` on the selected
branch. SQL runs through the API. Neither command fetches a password. The
server limits SQL to 30 seconds, 1,000 returned rows and a 1 MiB result.
`rowCount` can exceed the number of returned rows. The last tabular result
of a script is displayed. Schema introspection reads one snapshot and
reports an error if its entire document does not fit. The CLI waits for
any required pre-execution approval. It never retries SQL after a server
execution error or a network failure.

Database create/delete/start/stop and branch create/delete return an operation
receipt in both output modes, for accepted HTTP 202 and terminal HTTP 200.
`pending`/`running` describe acceptance; `succeeded` confirms completion. The
allowlisted JSON includes `operationId`, `operationType`, `status`, `result` and
available `pendingReason`/`errorCode`. Creation and replay return only the
receipt. Use `nrz db connection DATABASE_UUID` for a separately authorized
credential read. The JSON result contains sensitive connection information.
Missing or mismatched receipts fail the command without a mutation retry.

Reading a receipt requires `kaiki.operations.read`. In `db list` and `db info`,
`operationsAvailable` reports whether the current credential can read
operation details now. This can change when approval windows expire.
For access inherited solely through a child branch, the database response can
omit main compute details. The CLI reports `cuSize: null` and omits the CU size
in human output.
`nrz db create --wait --json` follows the operation using its receipt ID
and emits the final receipt. Waiting fails on `failed`/`cancelled` and
reports the durable error code. Plain operation inspection prints failed status
without turning the read itself into a failed command.

Create and branch creation send one UUIDv7 Idempotency-Key per attempt. The key
is shown before the request (in structured stderr progress when using JSON) and
included with JSON receipts. Preserve stderr when the response can be
lost: stdout remains one error object on failure. To repeat an attempt after an
uncertain network outcome, preserve the key and exact request:
`nrz db create --name primary --idempotency-key <UUIDv7>`. Network errors never
trigger an automatic mutation retry. If admission needs approval, the CLI
waits and resubmits that step with the same key. If interrupted before admission,
repeat with `--access-request-id` and the same inputs to restore the generated key.
The same rule restores generated `deploy-set` keys and KV store, branch and fork
IDs. Explicit IDs and keys must be repeated unchanged.

`nrz db operation <OPERATION_ID> --database <DATABASE_UUID> [--wait]` reads the
receipt without requiring a live database list/detail or connection read. A
UUID in `[db].database` works after deletion as well. Receipt reads recheck API
permissions; denied requests do not fall back to other endpoints.

Interactive project selection (`nrz link` and unlinked `nrz deploy`) reads all
project pages. Missing or repeated pages produce an error instead of presenting
an incomplete list.
