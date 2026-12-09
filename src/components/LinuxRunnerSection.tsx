import { useEffect, useState } from "react";

import { api } from "../api/tauri";
import type { InstalledRunner, LinuxRunnerConfig, RunnerKind } from "../types/launcher";

interface LinuxRunnerSectionProps {
  runner: LinuxRunnerConfig;
  onPickPrefix: () => Promise<string | null>;
  onSave: (runner: LinuxRunnerConfig) => void;
}

const envToText = (env: [string, string][]) => env.map(([k, v]) => `${k}=${v}`).join("\n");

const textToEnv = (text: string): [string, string][] =>
  text.split("\n").flatMap((line): [string, string][] => {
    const eq = line.indexOf("=");
    const key = line.slice(0, eq).trim();
    return eq > 0 && key ? [[key, line.slice(eq + 1)]] : [];
  });

export function LinuxRunnerSection({ runner, onPickPrefix, onSave }: LinuxRunnerSectionProps) {
  const [kind, setKind] = useState<RunnerKind>(runner.kind);
  const [command, setCommand] = useState(runner.command ?? "");
  const [prefix, setPrefix] = useState(runner.prefix ?? "");
  const [envText, setEnvText] = useState(envToText(runner.env));

  const [installed, setInstalled] = useState<InstalledRunner[]>([]);

  useEffect(() => {
    api.listLinuxRunners().then(setInstalled).catch(() => {});
  }, []);

  return (
    <section className="section-block">
      <h2 className="section-heading">Linux runner</h2>
      <div className="flat-list">
        <div className="flat-row">
          <div className="flat-row-main">
            <span className="flat-row-title">Installed Wine &amp; Proton</span>
            <span className="flat-row-sub">
              Pick one found on this computer to fill in the two fields below.
            </span>
          </div>
          <select
            aria-label="Installed Wine and Proton"
            className="select"
            value={installed.some((r) => r.command === command) ? command : ""}
            onChange={(e) => {
              const picked = installed.find((r) => r.command === e.target.value);
              if (!picked) return;
              setKind(picked.kind);
              setCommand(picked.command);
            }}
          >
            <option value="">Choose…</option>
            {installed.map((r) => (
              <option key={r.command} value={r.command}>
                {r.label}
              </option>
            ))}
          </select>
        </div>

        <div className="flat-row">
          <div className="flat-row-main">
            <span className="flat-row-title">Runner</span>
            <span className="flat-row-sub">
              Auto uses <span className="mono">umu-run</span> if installed, otherwise Proton (when
              nothing else here is filled in), otherwise <span className="mono">wine</span>.
            </span>
          </div>
          <select
            aria-label="Runner"
            className="select"
            value={kind}
            onChange={(e) => setKind(e.target.value as RunnerKind)}
          >
            <option value="auto">Auto</option>
            <option value="wine">Wine</option>
            <option value="umu">umu-run</option>
            <option value="proton">Proton</option>
            <option value="custom">Custom</option>
          </select>
        </div>

        <div className="flat-row">
          <div className="flat-row-main">
            <span className="flat-row-title">Runner command</span>
            <span className="flat-row-sub">
              Path or name of the runner binary. Blank uses the default for the runner; required for
              Custom.
            </span>
          </div>
          <input
            aria-label="Runner command"
            className="input mono"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
          />
        </div>

        <div className="flat-row">
          <div className="flat-row-main">
            <span className="flat-row-title">Wine prefix</span>
            <span className="flat-row-sub">
              For Proton and umu this is the compat-data folder. Blank: Proton gets a new one made
              for it; the others use <span className="mono">$WINEPREFIX</span>, then{" "}
              <span className="mono">~/.wine</span>.
            </span>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            <input
              aria-label="Wine prefix"
              className="input mono"
              value={prefix}
              onChange={(e) => setPrefix(e.target.value)}
            />
            <button
              type="button"
              className="btn"
              onClick={async () => {
                const picked = await onPickPrefix();
                if (picked) setPrefix(picked);
              }}
            >
              Browse
            </button>
          </div>
        </div>

        <div className="flat-row" style={{ alignItems: "flex-start" }}>
          <div className="flat-row-main">
            <span className="flat-row-title">Environment</span>
            <span className="flat-row-sub">
              One <span className="mono">KEY=VALUE</span> per line, e.g.{" "}
              <span className="mono">PROTONPATH=GE-Proton</span>.
            </span>
          </div>
          <textarea
            aria-label="Runner environment"
            className="input mono"
            rows={3}
            style={{ height: "auto" }}
            value={envText}
            onChange={(e) => setEnvText(e.target.value)}
          />
        </div>
      </div>
      <button
        type="button"
        className="btn btn-primary"
        onClick={() =>
          onSave({
            kind,
            command: command.trim() || null,
            prefix: prefix.trim() || null,
            env: textToEnv(envText),
          })
        }
      >
        Save runner
      </button>
    </section>
  );
}
