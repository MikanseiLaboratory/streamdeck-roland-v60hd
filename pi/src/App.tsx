import { useEffect, useState } from "react";
import {
  usePluginMessage,
  useSendToPlugin,
  useSettings,
  useStreamDeck
} from "@mikanseilaboratory/streamdeck-pi-client";

const PREFIX = "com.flowingspdg.roland.v60hd.";

type EndpointInfo = { host: string; status: string };

type Payload = {
  status?: string;
  endpoints?: EndpointInfo[];
};

type Settings = {
  host: string;
  connection_mode: string;
  source: string;
  tally_check: string;
  composition_op: string;
  trans_op: string;
  trans_type: string;
  tenths: string;
  pinp_key: string;
  pos_h: string;
  pos_v: string;
  dsk_op: string;
  value: string;
  output: string;
  output_assign: string;
  channel6: string;
  slot: string;
  audio_op: string;
  audio_input: string;
  analog_input: string;
  system_op: string;
  hdcp: string;
  test_pattern: string;
  test_tone: string;
};

const defaults: Settings = {
  host: "",
  connection_mode: "manual",
  source: "sdi:1",
  tally_check: "",
  composition_op: "pinp1",
  trans_op: "type",
  trans_type: "mix",
  tenths: "10",
  pinp_key: "1",
  pos_h: "0",
  pos_v: "0",
  dsk_op: "source",
  value: "",
  output: "sdi1",
  output_assign: "program",
  channel6: "hdmi",
  slot: "1",
  audio_op: "input_level",
  audio_input: "0",
  analog_input: "0",
  system_op: "hdcp",
  hdcp: "off",
  test_pattern: "0",
  test_tone: "0"
};

const VIDEO_SOURCES: [string, string][] = [
  ["sdi:1", "SDI IN 1"],
  ["sdi:2", "SDI IN 2"],
  ["sdi:3", "SDI IN 3"],
  ["sdi:4", "SDI IN 4"],
  ["hdmi:5", "HDMI IN 5"],
  ["hdmi_rgb:6", "HDMI/RGB IN 6"],
  ["still:7", "STILL/BKG IN 7"],
  ["still:8", "STILL/BKG IN 8"]
];

function SelectRow({
  label,
  value,
  options,
  onChange
}: {
  label: string;
  value: string;
  options: [string, string][];
  onChange: (next: string) => void;
}) {
  return (
    <div className="row">
      <label>{label}</label>
      <div className="control">
        <select value={value} onChange={(event) => onChange(event.target.value)}>
          {options.map(([optionValue, optionLabel]) => (
            <option key={optionValue} value={optionValue}>
              {optionLabel}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
}

function TextRow({
  label,
  value,
  placeholder,
  type = "text",
  onChange
}: {
  label: string;
  value: string;
  placeholder?: string;
  type?: "text" | "number";
  onChange: (next: string) => void;
}) {
  return (
    <div className="row">
      <label>{label}</label>
      <div className="control">
        <input
          type={type}
          value={value}
          placeholder={placeholder}
          onChange={(event) => onChange(event.target.value)}
        />
      </div>
    </div>
  );
}

export function App() {
  const deck = useStreamDeck();
  const action = useSettings<Settings>(defaults);
  const send = useSendToPlugin();
  const [status, setStatus] = useState("Not connected");
  const [endpoints, setEndpoints] = useState<EndpointInfo[]>([]);

  const short = (deck.actionInfo?.action ?? PREFIX).replace(PREFIX, "");
  const settings = action.settings;

  const write = (patch: Partial<Settings>) => action.setSettings((previous) => ({ ...previous, ...patch }));

  useEffect(() => {
    send({ property_inspector: "propertyInspectorConnected" });
  }, [send]);

  usePluginMessage((payload: Payload) => {
    if (payload.status) setStatus(payload.status);
    if (payload.endpoints) setEndpoints(payload.endpoints);
  });

  const manual = settings.connection_mode !== "saved";
  const shows = (...kinds: string[]) => kinds.includes(short);
  const connectionOptions: [string, string][] = [
    ["manual", "Enter IP"],
    ...endpoints.map((endpoint): [string, string] => [endpoint.host, `${endpoint.host} · ${endpoint.status}`])
  ];

  const pick = settings.connection_mode === "saved" ? settings.host : "manual";

  return (
    <div>
      <h1>Roland V-60HD</h1>

      <SelectRow
        label="Connection"
        value={connectionOptions.some(([value]) => value === pick) ? pick : "manual"}
        options={connectionOptions}
        onChange={(next) => {
          if (next === "manual") {
            write({ connection_mode: "manual" });
          } else {
            write({ connection_mode: "saved", host: next });
          }
        }}
      />

      <div className="row">
        <label>Status</label>
        <div className="control">
          <span className="status">{status}</span>
        </div>
      </div>

      {manual && (
        <>
          <TextRow label="Host" value={settings.host} placeholder="192.168.2.254" onChange={(host) => write({ host })} />
          <div className="row">
            <label />
            <div className="control">
              <button
                type="button"
                onClick={() => {
                  setStatus("Testing…");
                  send({ command: "test_connection", host: settings.host });
                }}
              >
                Test connection
              </button>
            </div>
          </div>
        </>
      )}

      {shows("select.pgm", "select.pst", "select.aux", "dsk") && (
        <SelectRow label="Source" value={settings.source} options={VIDEO_SOURCES} onChange={(source) => write({ source })} />
      )}

      {shows("select.pgm", "select.pst") && (
        <SelectRow
          label="Tally Check"
          value={settings.tally_check}
          options={[
            ["off", "Off"],
            ["prv", "PRV"],
            ["pgm", "PGM"],
            ["both", "PRV/PGM"]
          ]}
          onChange={(tally_check) => write({ tally_check })}
        />
      )}

      {shows("composition") && (
        <SelectRow
          label="Button"
          value={settings.composition_op}
          options={[
            ["pinp1", "PinP 1"],
            ["pinp2", "PinP 2"],
            ["split", "SPLIT"],
            ["dsk", "DSK"],
            ["dsk_pvw", "DSK PVW"],
            ["auto_mixing", "AUTO MIXING"],
            ["output_fade", "OUTPUT FADE"]
          ]}
          onChange={(composition_op) => write({ composition_op })}
        />
      )}

      {shows("transition") && (
        <>
          <SelectRow
            label="Operation"
            value={settings.trans_op}
            options={[
              ["type", "Mix / Wipe"],
              ["time", "Time"]
            ]}
            onChange={(trans_op) => write({ trans_op })}
          />
          <SelectRow
            label="Mix/Wipe"
            value={settings.trans_type}
            options={[
              ["mix", "Mix"],
              ["wipe1", "Wipe 1"],
              ["wipe2", "Wipe 2"]
            ]}
            onChange={(trans_type) => write({ trans_type })}
          />
          <TextRow
            label="Tenths"
            type="number"
            value={settings.tenths}
            onChange={(tenths) => write({ tenths })}
          />
        </>
      )}

      {shows("pinp") && (
        <SelectRow
          label="PinP"
          value={settings.pinp_key}
          options={[
            ["1", "PinP 1"],
            ["2", "PinP 2"]
          ]}
          onChange={(pinp_key) => write({ pinp_key })}
        />
      )}

      {shows("pinp", "split") && (
        <>
          <TextRow label="H / Pos 1" type="number" value={settings.pos_h} onChange={(pos_h) => write({ pos_h })} />
          <TextRow label="V / Pos 2" type="number" value={settings.pos_v} onChange={(pos_v) => write({ pos_v })} />
        </>
      )}

      {shows("dsk") && (
        <SelectRow
          label="Operation"
          value={settings.dsk_op}
          options={[
            ["source", "Source"],
            ["key_level", "Key level"],
            ["key_gain", "Key gain"]
          ]}
          onChange={(dsk_op) => write({ dsk_op })}
        />
      )}

      {shows("output.assign") && (
        <>
          <SelectRow
            label="Output"
            value={settings.output}
            options={[
              ["sdi1", "SDI OUT 1"],
              ["sdi2", "SDI OUT 2"],
              ["hdmi1", "HDMI OUT 1"],
              ["hdmi2", "HDMI OUT 2"]
            ]}
            onChange={(output) => write({ output })}
          />
          <SelectRow
            label="Bus"
            value={settings.output_assign}
            options={[
              ["program", "Program"],
              ["preview", "PRV"],
              ["aux", "AUX"]
            ]}
            onChange={(output_assign) => write({ output_assign })}
          />
        </>
      )}

      {shows("channel6") && (
        <SelectRow
          label="Connector"
          value={settings.channel6}
          options={[
            ["hdmi", "HDMI"],
            ["rgb", "RGB/Component"]
          ]}
          onChange={(channel6) => write({ channel6 })}
        />
      )}

      {shows("memory") && (
        <SelectRow
          label="Slot"
          value={settings.slot}
          options={Array.from({ length: 8 }, (_, index): [string, string] => [String(index + 1), String(index + 1)])}
          onChange={(slot) => write({ slot })}
        />
      )}

      {shows("audio") && (
        <>
          <SelectRow
            label="Operation"
            value={settings.audio_op}
            options={[
              ["input_level", "Input level"],
              ["master", "Master out"],
              ["aux", "AUX level"],
              ["delay", "Input delay"],
              ["mute", "Mute"],
              ["solo", "Solo"]
            ]}
            onChange={(audio_op) => write({ audio_op })}
          />
          <SelectRow
            label="Input"
            value={settings.audio_input}
            options={[
              ["0", "AUDIO IN 1"],
              ["1", "AUDIO IN 2"],
              ["2", "AUDIO IN 3"],
              ["3", "AUDIO IN 4"],
              ["4", "AUDIO IN 5/6"],
              ["5", "SDI 1"],
              ["6", "SDI 2"],
              ["7", "SDI 3"],
              ["8", "SDI 4"],
              ["9", "HDMI 5"],
              ["10", "HDMI 6"]
            ]}
            onChange={(audio_input) => write({ audio_input })}
          />
          <SelectRow
            label="Analog"
            value={settings.analog_input}
            options={[
              ["0", "AUDIO IN 1"],
              ["1", "AUDIO IN 2"],
              ["2", "AUDIO IN 3"],
              ["3", "AUDIO IN 4"],
              ["4", "AUDIO IN 5/6"]
            ]}
            onChange={(analog_input) => write({ analog_input })}
          />
        </>
      )}

      {shows("system") && (
        <>
          <SelectRow
            label="Operation"
            value={settings.system_op}
            options={[
              ["hdcp", "HDCP"],
              ["test_pattern", "Test pattern"],
              ["test_tone", "Test tone"]
            ]}
            onChange={(system_op) => write({ system_op })}
          />
          <SelectRow
            label="HDCP"
            value={settings.hdcp}
            options={[
              ["off", "Off"],
              ["on", "On"]
            ]}
            onChange={(hdcp) => write({ hdcp })}
          />
          <SelectRow
            label="Pattern"
            value={settings.test_pattern}
            options={[
              ["0", "Off"],
              ["1", "75% color bar"],
              ["2", "100% color bar"],
              ["3", "Ramp"],
              ["4", "Step"],
              ["5", "Hatch"]
            ]}
            onChange={(test_pattern) => write({ test_pattern })}
          />
          <SelectRow
            label="Tone"
            value={settings.test_tone}
            options={[
              ["0", "Off"],
              ["1", "-20dB 1kHz"],
              ["2", "-10dB 1kHz"],
              ["3", "0dB 1kHz"],
              ["4", "-20dB 400Hz"],
              ["5", "-10dB 400Hz"],
              ["6", "0dB 400Hz"]
            ]}
            onChange={(test_tone) => write({ test_tone })}
          />
        </>
      )}

      {shows("dsk", "audio") && (
        <TextRow
          label="Value"
          value={settings.value}
          placeholder="level / delay tenths"
          onChange={(value) => write({ value })}
        />
      )}

      <p className="hint">Settings save as you change them.</p>
    </div>
  );
}