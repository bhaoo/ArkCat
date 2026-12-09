import { BaseDirectory, writeFile } from '@tauri-apps/plugin-fs';
import { downloadDir, join } from '@tauri-apps/api/path';
import type { Cell } from 'write-excel-file/browser';
import type { PullEvent } from '~/types/gacha';

type ExportCell = string | number | Cell;
type ExportRow = ExportCell[];

const RARITY_TEXT_COLOR: Record<number, string> = {
  6: '#ff8904',
  5: '#fdc700',
  4: '#ad46ff',
  3: '#2b7fff',
};

const NEW_TEXT_COLOR = '#d60000';
const HEADER_TEXT_COLOR = '#1f4e79';
const UP_TEXT_COLOR = '#16a34a';
const OFF_BANNER_TEXT_COLOR = '#ea580c';

const EXPORT_HEADERS = [
  '时间',
  '干员名称',
  '星级',
  '卡池名称',
  '保底分组',
  '规则类型',
  '是否New',
  '是否UP',
] as const;

const EXPORT_COLUMNS = [
  { width: 20 },
  { width: 20 },
  { width: 8 },
  { width: 24 },
  { width: 20 },
  { width: 16 },
  { width: 10 },
  { width: 10 },
];

const pad2 = (n: number) => String(n).padStart(2, '0');

const formatTime = (ms: number) => {
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return '';
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
};

const formatFileStamp = (d: Date) =>
  `${d.getFullYear()}${pad2(d.getMonth() + 1)}${pad2(d.getDate())}_${pad2(d.getHours())}${pad2(d.getMinutes())}${pad2(d.getSeconds())}`;

const sanitizeFilenamePart = (value: string) =>
  value
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_')
    .replace(/\s+/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 48) || 'export';

const headerRow = (): ExportRow =>
  Array.from(EXPORT_HEADERS).map<ExportCell>((label) => ({
    value: label,
    textColor: HEADER_TEXT_COLOR,
    fontWeight: 'bold',
  }));

const rarityCell = (star: number): ExportCell => {
  if (!Number.isFinite(star)) return '';
  const textColor = RARITY_TEXT_COLOR[star];
  return textColor ? { value: star, textColor } : star;
};

const newCell = (isNew?: boolean): ExportCell =>
  isNew ? { value: '是', textColor: NEW_TEXT_COLOR, fontWeight: 'bold' } : '否';

const upCell = (isUp: boolean | null): ExportCell => {
  if (isUp === true) return { value: 'UP', textColor: UP_TEXT_COLOR, fontWeight: 'bold' };
  if (isUp === false) return { value: '歪', textColor: OFF_BANNER_TEXT_COLOR };
  return '-';
};

export interface ExcelExportResult {
  fileName: string;
  filePath: string;
  count: number;
}

export const useExcelExport = () => {
  const isExporting = useState<boolean>('excel-exporting', () => false);

  const exportArknightsExcel = async (
    events: PullEvent[],
    accountLabel: string,
  ): Promise<ExcelExportResult> => {
    if (!events.length) {
      throw new Error('暂无可导出的抽卡记录');
    }
    if (isExporting.value) {
      throw new Error('正在导出中，请稍候');
    }

    isExporting.value = true;
    try {
      const { default: writeXlsxFile } = await import('write-excel-file/browser');

      const dataRows: ExportRow[] = [...events]
        .sort((a, b) => b.ts - a.ts || b.order - a.order)
        .map((ev): ExportRow => [
          formatTime(ev.ts),
          String(ev.charName || ''),
          rarityCell(ev.star),
          String(ev.poolName || ''),
          String(ev.familyLabel || ''),
          String(ev.ruleType || ''),
          newCell(ev.isNew),
          upCell(ev.isUp),
        ]);

      const { toBlob } = writeXlsxFile([
        {
          sheet: '明日方舟寻访记录',
          columns: EXPORT_COLUMNS,
          data: [headerRow(), ...dataRows],
        },
      ]);

      const label = sanitizeFilenamePart(String(accountLabel || '').trim());
      const fileName = `ArkCat_${label}_${formatFileStamp(new Date())}.xlsx`;
      const blob = await toBlob();
      const buffer = await blob.arrayBuffer();

      await writeFile(fileName, new Uint8Array(buffer), {
        baseDir: BaseDirectory.Download,
      });

      const basePath = await downloadDir();
      const filePath = await join(basePath, fileName);

      return {
        fileName,
        filePath,
        count: dataRows.length,
      };
    } finally {
      isExporting.value = false;
    }
  };

  return {
    isExporting,
    exportArknightsExcel,
  };
};
