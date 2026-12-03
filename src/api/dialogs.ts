import { open, save } from "@tauri-apps/plugin-dialog";

const DATASET_EXTENSIONS = [
  "parquet",
  "csv",
  "tsv",
  "json",
  "ndjson",
  "jsonl",
  "sqlite",
  "db",
  "sqlite3",
];

export async function pickOpenDatasetFile(): Promise<string | null> {
  const selected = await open({
    title: "Open Dataset File",
    multiple: false,
    directory: false,
    filters: [
      {
        name: "Supported Datasets",
        extensions: DATASET_EXTENSIONS,
      },
      {
        name: "Parquet",
        extensions: ["parquet"],
      },
      {
        name: "Delimited Text",
        extensions: ["csv", "tsv"],
      },
      {
        name: "JSON / NDJSON",
        extensions: ["json", "ndjson", "jsonl"],
      },
      {
        name: "SQLite",
        extensions: ["sqlite", "db", "sqlite3"],
      },
    ],
  });

  if (typeof selected === "string") {
    return selected;
  }
  return null;
}

export async function pickSaveExportFile(
  defaultStem: string,
): Promise<string | null> {
  return save({
    title: "Export Filtered Dataset",
    defaultPath: `${defaultStem}_export.parquet`,
    filters: [
      { name: "Parquet", extensions: ["parquet"] },
      { name: "CSV", extensions: ["csv"] },
      { name: "JSON Array", extensions: ["json"] },
      { name: "NDJSON", extensions: ["ndjson"] },
    ],
  });
}
