export interface KeyStatus {
  configured: boolean;
  hint: string;
  /** Engines that use the key as it is. Missing when the app is older than its web part. */
  used_by?: string[];
  /** Engines that only receive it: they need their own setup for it, or may ignore it. */
  also_sent_to?: string[];
}

export type KeyStatuses = Record<string, KeyStatus>;

export interface KeySpec {
  key: string;
  label: string;
  /** Its name in Direct API chats, when they support it. */
  directProvider?: string;
  /** Set when the value is an address, which may be shown. */
  example?: string;
}

export const KEY_SPECS: KeySpec[] = [
  { key: "ANTHROPIC_API_KEY", label: "Anthropic", directProvider: "anthropic" },
  { key: "OPENAI_API_KEY", label: "OpenAI", directProvider: "openai" },
  { key: "GEMINI_API_KEY", label: "Google Gemini", directProvider: "gemini" },
  { key: "OPENROUTER_API_KEY", label: "OpenRouter", directProvider: "openrouter" },
  { key: "DEEPSEEK_API_KEY", label: "DeepSeek" },
  { key: "MOONSHOT_API_KEY", label: "Moonshot (Kimi)" },
  { key: "DASHSCOPE_API_KEY", label: "DashScope (Qwen)" },
  { key: "MINIMAX_API_KEY", label: "MiniMax" },
  { key: "ZHIPU_API_KEY", label: "Zhipu AI (GLM)" },
  { key: "KILOCODE_API_KEY", label: "Kilo Code" },
  {
    key: "OLLAMA_HOST",
    label: "Ollama server",
    directProvider: "ollama",
    example: "http://127.0.0.1:11434",
  },
];

/** The saved setting an error message asks for, if it names one. */
export function keyNamedIn(text: string): string | undefined {
  return KEY_SPECS.find((spec) => text.includes(spec.key))?.key;
}
