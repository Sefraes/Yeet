import {
  FileArchive,
  FileText,
  Image as ImageIcon,
  Music2,
  Film,
} from "lucide-react";
export function Kind({ file }: { file: string }) {
  const ext = file.split(".").pop()?.toLowerCase() || "";
  const Icon = /^(png|jpe?g|gif|webp|heic)$/.test(ext)
    ? ImageIcon
    : /^(mp4|mov|mkv|avi)$/.test(ext)
      ? Film
      : /^(mp3|wav|flac|ogg)$/.test(ext)
        ? Music2
        : /^(zip|rar|7z|tar|gz)$/.test(ext)
          ? FileArchive
          : FileText;
  return <Icon />;
}

export const unit = (n: number) => {
  let i = 0;
  while (n >= 1024 && i < 4) {
    i++;
    n /= 1024;
  }
  return (
    Number(n.toFixed(1)).toLocaleString("ru") +
    " " +
    ["Б", "КБ", "МБ", "ГБ", "ТБ"][i]
  );
};
