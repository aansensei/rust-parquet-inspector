import type { ColumnProfile, ColumnSchema, PageRow } from "./contracts";

export interface GridRowSlot {
  rowOffset: number;
  pageRow: PageRow | null;
}

export interface HeaderBinHover {
  label: string;
  count: number;
  rangeMin: number | null;
  rangeMax: number | null;
}

export interface HeaderTooltipState {
  column: ColumnSchema;
  profile: ColumnProfile | null;
  isLoading: boolean;
  anchorRect: {
    left: number;
    top: number;
    right: number;
    bottom: number;
  };
  hoveredBin: HeaderBinHover | null;
}

export type InspectorTab = "schema" | "detail";

export type DetailViewMode = "kv" | "json";

export interface NoticeBanner {
  kind: "info" | "success" | "error";
  message: string;
}
