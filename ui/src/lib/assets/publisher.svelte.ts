// Who published a version: picture, name and the git account (provider) they
// used. Known people come from Settings › Team and the user's own accounts;
// everyone else gets the GitHub/Gravatar picture of their address and the
// icon of the project's host.
import { api, entryOf, hostIcon, type Account, type HostIcon } from "../api";
import { assetsApi } from "../assetsApi";
import { avatarUrl } from "../avatar";
import { memberAvatar, sameHost, settingsApi, type TeamMember } from "../settingsApi";

export interface Publisher {
  name: string;
  email: string;
  avatar: string | null;
  icon: HostIcon;
  /** Username on the host, if known. */
  handle: string | null;
  /** Label of the provider, e.g. "GitHub". */
  provider: string;
}

const ctx = $state<{ team: TeamMember[]; accounts: Account[]; host: string | null; loaded: boolean }>({
  team: [],
  accounts: [],
  host: null,
  loaded: false,
});

let loading: Promise<void> | null = null;
/** Loads team, accounts and the project's host once per window. */
export function loadPublisherContext(): Promise<void> {
  loading ??= Promise.all([
    settingsApi.team().catch(() => [] as TeamMember[]),
    api.listAccounts().catch(() => [] as Account[]),
    assetsApi.remoteHost().catch(() => null),
  ]).then(([team, accounts, host]) => {
    ctx.team = team;
    ctx.accounts = accounts;
    ctx.host = host;
    ctx.loaded = true;
  });
  return loading;
}

const LABEL: Record<HostIcon, string> = {
  github: "GitHub",
  gitlab: "GitLab",
  gitea: "Gitea",
  forgejo: "Forgejo",
  bitbucket: "Bitbucket",
  git: "Git",
};

export function publisherOf(name: string, email: string): Publisher {
  const e = email.trim().toLowerCase();
  const host = ctx.host;
  const projectIcon = hostIcon(host, ctx.accounts);
  const base: Publisher = {
    name,
    email,
    avatar: avatarUrl(email, 28),
    icon: projectIcon,
    handle: null,
    provider: LABEL[projectIcon],
  };

  const gh = /^(?:\d+\+)?([^@+]+)@users\.noreply\.github\.com$/.exec(e);
  if (gh) return { ...base, icon: "github", handle: gh[1], provider: "GitHub" };

  const member = ctx.team.find((m) => m.emails.some((x) => x.trim().toLowerCase() === e));
  if (member) {
    const id = member.identities.find((i) => host && sameHost(i.host, host)) ?? member.identities[0] ?? null;
    const icon = id ? entryOf(id).icons[0] : projectIcon;
    return {
      ...base,
      name: member.name || name,
      avatar: memberAvatar(member) ?? base.avatar,
      icon,
      handle: id?.username ?? null,
      provider: LABEL[icon],
    };
  }

  // The user's own accounts: prefer the one on the project's host.
  const mine = ctx.accounts.filter((a) => a.authorEmail.trim().toLowerCase() === e);
  const account = mine.find((a) => host && sameHost(a.host, host)) ?? mine[0];
  if (account) {
    const icon = entryOf(account).icons[0];
    return { ...base, icon, handle: account.username, provider: LABEL[icon] };
  }
  return base;
}
