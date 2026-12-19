import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, X, Search, UserRoundPlus, ChevronRight } from "lucide-react";

type Person = {
  public_id?: string;
  name: string;
  username: string;
  relation: string;
  devices: string[];
};
export type Account = {
  public_id?: string;
  rename_after?: string;
  configured: boolean;
  signed: boolean;
  offline: boolean;
  name: string;
  username: string;
  people: Person[];
  blocked: string[];
};
export const guest: Account = {
  configured: false,
  signed: false,
  offline: false,
  name: "",
  username: "",
  people: [],
  blocked: [],
};
export const devices = (a: Account, id: string) =>
  a.people.find((p) => p.relation === "friend" && p.devices.includes(id))
    ?.devices || [id];

export function Accounts({
  user,
  close,
  legacy,
  settings,
}: {
  user: Account;
  close: () => void;
  legacy: () => void;
  settings: boolean;
}) {
  const [step, screen] = useState<"login" | "signup" | "verify">("login");
  const [email, setEmail] = useState(""),
    [name, setName] = useState(user.name),
    [nick, setNick] = useState(user.username);
  const [found, result] = useState<Person>(),
    [busy, wait] = useState(false),
    [error, fail] = useState("");
  const [query, search] = useState("");
  async function run(op: string, fields: Record<string, string> = {}) {
    wait(true);
    fail("");
    try {
      const response = await invoke<
        Person & { verify?: boolean; setup?: boolean }
      >("account", {
        op,
        form: fields,
      });
      if (response?.setup) return;
      if (response?.verify) {
        screen("verify");
        return;
      }
      if (op === "find") {
        result(response);
        return;
      }
      if (
        ["discord", "login", "signup", "verify", "profile", "logout"].includes(
          op,
        )
      ) {
        close();
        return;
      }
      result(undefined);
      search("");
    } catch (e) {
      fail(String(e));
    } finally {
      wait(false);
    }
  }
  const action = (op: string, username: string) => run(op, { username });
  const errorBox = error && (
    <p role="alert" className="error">
      {error}
    </p>
  );
  const old = (
    <button className="probe" onClick={legacy}>
      Подключить старую версию <ChevronRight />
    </button>
  );
  if (!user.configured)
    return (
      <>
        <h2>Друзья</h2>
        <p>
          В этой тестовой сборке сервис аккаунтов ещё не подключён. Сохранённые
          друзья и передачи доступны.
        </p>
        {old}
      </>
    );
  const next = user.rename_after ? Date.parse(user.rename_after) : 0;
  const setup = user.signed && !user.username;
  if (!user.signed || setup || settings) {
    const profile = user.signed;
    const verify = !profile && step === "verify";
    const create = !profile && step === "signup";
    const heading = setup
      ? "Выберите @username"
      : profile
        ? "Аккаунт"
        : verify
          ? "Проверьте почту"
          : create
            ? "Регистрация"
            : "Вход в Yeet";
    return (
      <>
        <h2>{heading}</h2>
        <form
          className="auth"
          onSubmit={(e) => {
            e.preventDefault();
            const data = new FormData(e.currentTarget);
            if (profile) run("profile", { username: nick, name });
            else if (verify)
              run("verify", { email, code: String(data.get("code")) });
            else
              run(step, {
                email,
                password: String(data.get("password")),
                ...(create ? { username: nick, name } : {}),
              });
          }}
        >
          {profile && !setup && <b>@{user.username}</b>}
          {verify ? (
            <>
              <small>
                Откройте письмо на {email}. Если в нём ссылка, подтвердите адрес
                и войдите. Если указан код, введите его здесь.
              </small>
              <input
                autoFocus
                aria-label="Код из письма"
                name="code"
                inputMode="numeric"
                autoComplete="one-time-code"
                placeholder="Код из письма"
                required
              />
            </>
          ) : (
            <>
              {(create || profile) && (
                <>
                  {(!profile || setup || user.public_id) && (
                    <label>
                      Имя пользователя
                      <input
                        disabled={!!(profile && !setup && next > Date.now())}
                        value={nick}
                        autoCapitalize="none"
                        spellCheck={false}
                        onChange={(e) => setNick(e.target.value)}
                        required
                        placeholder="@username"
                        maxLength={25}
                      />
                      {profile && !setup && (
                        <small>
                          {next > Date.now()
                            ? "Следующая смена доступна " +
                              new Date(next).toLocaleString("ru-RU")
                            : "Смена доступна сейчас · один раз в 7 дней"}
                          . Прежнее имя резервируется на 7 дней.
                        </small>
                      )}
                    </label>
                  )}
                  <label>
                    Как вас видят друзья
                    <input
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      maxLength={36}
                      required
                      placeholder="Ваше имя"
                    />
                  </label>
                </>
              )}
              {!profile && (
                <>
                  <label>
                    Электронная почта
                    <input
                      type="email"
                      autoComplete="email"
                      value={email}
                      onChange={(e) => setEmail(e.target.value)}
                      required
                      placeholder="name@example.com"
                    />
                  </label>
                  <label>
                    Пароль
                    <input
                      type="password"
                      name="password"
                      autoComplete={
                        create ? "new-password" : "current-password"
                      }
                      required
                      minLength={create ? 10 : 1}
                      placeholder={create ? "От 10 символов" : "Введите пароль"}
                    />
                  </label>
                </>
              )}
            </>
          )}
          {errorBox}
          <button disabled={busy} className="primary submit">
            {busy
              ? "Подождите…"
              : profile
                ? "Сохранить"
                : verify
                  ? "Подтвердить"
                  : create
                    ? "Создать аккаунт"
                    : "Войти"}
          </button>
        </form>
        {!profile && !verify && (
          <button
            className="probe"
            disabled={busy}
            onClick={() => run("discord")}
          >
            Войти через Discord
          </button>
        )}
        {profile ? (
          <button
            disabled={busy}
            className="probe"
            onClick={() => run("logout")}
          >
            Выйти на этом устройстве
          </button>
        ) : (
          <>
            <button
              className="probe"
              disabled={busy}
              onClick={() => {
                fail("");
                screen(step === "login" ? "signup" : "login");
              }}
            >
              {step === "login" ? "Зарегистрироваться" : "У меня есть аккаунт"}
            </button>
            {step === "login" && old}
          </>
        )}
      </>
    );
  }
  const incoming = user.people.filter((p) => p.relation === "incoming");
  const known = found && user.people.find((p) => p.username === found.username);
  return (
    <>
      <h2>Друзья</h2>
      <form
        className="line people-search"
        onSubmit={(e) => {
          e.preventDefault();
          run("find", { username: query });
        }}
      >
        <input
          autoFocus
          value={query}
          onChange={(e) => {
            search(e.target.value);
            result(undefined);
            fail("");
          }}
          placeholder="Найти по @username"
          maxLength={25}
          required
        />
        <button className="primary" aria-label="Найти" disabled={busy}>
          <Search />
        </button>
      </form>
      {errorBox}
      {found && (
        <div className="line person">
          <div>
            <b>{found.name}</b>
            <small>@{found.username}</small>
          </div>
          {known ? (
            <small>
              {known.relation === "friend"
                ? "В друзьях"
                : known.relation === "incoming"
                  ? "Входящая заявка"
                  : "Заявка отправлена"}
            </small>
          ) : (
            <button
              className="primary"
              disabled={busy}
              onClick={() => action("request", found.username)}
            >
              <UserRoundPlus />
              Добавить
            </button>
          )}
        </div>
      )}
      {incoming.length > 0 && <h3>Заявки</h3>}
      {incoming.map((p) => (
        <div key={p.username} className="line person">
          <div>
            <b>{p.name}</b>
            <small>@{p.username}</small>
          </div>
          <button
            className="primary"
            disabled={busy}
            aria-label="Принять"
            onClick={() => action("accept", p.username)}
          >
            <Check />
          </button>
          <button
            disabled={busy}
            aria-label="Отклонить"
            onClick={() => action("decline", p.username)}
          >
            <X />
          </button>
        </div>
      ))}
      {user.people.length > 0 && (
        <details>
          <summary>Управление друзьями и заявками</summary>
          {user.people.map((p) => (
            <div key={p.username} className="person">
              <b>@{p.username}</b>
              <div className="line">
                <button
                  disabled={busy}
                  onClick={() => action("remove", p.username)}
                >
                  {p.relation === "friend"
                    ? "Удалить"
                    : p.relation === "incoming"
                      ? "Отклонить"
                      : "Отменить заявку"}
                </button>
                <button
                  disabled={busy}
                  onClick={() => action("block", p.username)}
                >
                  Заблокировать
                </button>
              </div>
            </div>
          ))}
        </details>
      )}
      {user.blocked.length > 0 && (
        <details>
          <summary>Заблокированные</summary>
          {user.blocked.map((u) => (
            <div key={u} className="line person">
              <b>@{u}</b>
              <button disabled={busy} onClick={() => action("unblock", u)}>
                Разблокировать
              </button>
            </div>
          ))}
        </details>
      )}
      <small>Ваше имя для поиска · @{user.username}</small>
      {old}
    </>
  );
}
