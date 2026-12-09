// The app's icons: Hugeicons' free set (MIT, @hugeicons/core-free-icons), under the
// names the code used with lucide-react so each import only changed its path.
// Size them with className (size-4) like before; the stroke is Hugeicons' 1.5.

import { forwardRef } from "react";
import { HugeiconsIcon, type HugeiconsProps, type IconSvgElement } from "@hugeicons/react";
import {
  Alert02Icon,
  AlertCircleIcon,
  ArrowDown01Icon,
  ArrowDown02Icon,
  ArrowExpand01Icon,
  ArrowLeft01Icon,
  ArrowLeft02Icon,
  ArrowLeftDoubleIcon,
  ArrowMoveDownRightIcon,
  ArrowRight01Icon,
  ArrowRight02Icon,
  ArrowRightDoubleIcon,
  ArrowShrink02Icon,
  ArrowUp01Icon,
  ArrowUp02Icon,
  Attachment01Icon,
  AudioWave01Icon,
  Backward01Icon,
  BlockedIcon,
  BrowserIcon,
  Calendar03Icon,
  Cancel01Icon,
  CancelCircleIcon,
  CheckmarkCircle02Icon,
  CircleIcon,
  Clock01Icon,
  CodeSquareIcon,
  ColorPickerIcon,
  ComputerIcon,
  CookieIcon,
  Copy01Icon,
  CpuIcon,
  CropIcon,
  Cursor01Icon,
  CursorPointer01Icon,
  Delete02Icon,
  Download04Icon,
  DragDropVerticalIcon,
  EraserIcon,
  File01Icon,
  File02Icon,
  FileScriptIcon,
  FileVideoIcon,
  FileZipIcon,
  Film01Icon,
  Folder01Icon,
  FolderAddIcon,
  FolderOpenIcon,
  FolderSyncIcon,
  Forward01Icon,
  HashtagIcon,
  Heading01Icon,
  Heading02Icon,
  Heading03Icon,
  Image01Icon,
  InformationCircleIcon,
  Key01Icon,
  LayoutTwoRowIcon,
  LeftToRightListBulletIcon,
  LeftToRightListNumberIcon,
  Link01Icon,
  Link02Icon,
  Loading03Icon,
  Logout01Icon,
  Mic01Icon,
  MicOff01Icon,
  MinusSignIcon,
  Moon02Icon,
  MoreHorizontalIcon,
  NextIcon,
  ParagraphIcon,
  PauseIcon,
  PencilEdit02Icon,
  PlayIcon,
  PlayListIcon,
  PlusSignIcon,
  QuoteDownIcon,
  RecordIcon,
  Redo02Icon,
  RefreshIcon,
  RotateLeft01Icon,
  RotateRight01Icon,
  Scissor01Icon,
  Search01Icon,
  ServerIcon,
  SlidersHorizontalIcon,
  SmileIcon,
  SourceCodeIcon,
  SparklesIcon,
  SquareIcon,
  StarIcon,
  SubtitleIcon,
  Sun03Icon,
  SunCloud02Icon,
  Target02Icon,
  TextBoldIcon,
  TextItalicIcon,
  TextStrikethroughIcon,
  Tick02Icon,
  Undo02Icon,
  UnfoldMoreIcon,
  Unlink01Icon,
  Upload04Icon,
  Video01Icon,
  Video02Icon,
  VideoOffIcon,
  ViewIcon,
  VolumeHighIcon,
  VolumeOffIcon,
  Wifi01Icon,
  WifiOff01Icon,
  ZoomInAreaIcon,
  Timer02Icon,
  ViewOffIcon,
  LibraryIcon,
  GridViewIcon,
  HardDriveIcon,
  FolderVideoIcon,
  PlayCircleIcon,
  SortingDownIcon,
} from "@hugeicons/core-free-icons";

export type IconProps = Omit<HugeiconsProps, "icon" | "ref">;
export type Icon = ReturnType<typeof make>;
/** lucide-react's name for an icon component type. */
export type LucideIcon = Icon;

function make(icon: IconSvgElement, name: string) {
  const C = forwardRef<SVGSVGElement, IconProps>((props, ref) => <HugeiconsIcon ref={ref} icon={icon} {...props} />);
  C.displayName = name;
  return C;
}

export const AlertTriangle = make(Alert02Icon, "AlertTriangle");
export const AppWindow = make(BrowserIcon, "AppWindow");
export const ArrowDown = make(ArrowDown02Icon, "ArrowDown");
export const ArrowDownToLine = make(Download04Icon, "ArrowDownToLine");
export const ArrowLeft = make(ArrowLeft02Icon, "ArrowLeft");
export const ArrowLeftToLine = make(ArrowLeftDoubleIcon, "ArrowLeftToLine");
export const ArrowRight = make(ArrowRight02Icon, "ArrowRight");
export const ArrowRightToLine = make(ArrowRightDoubleIcon, "ArrowRightToLine");
export const ArrowUp = make(ArrowUp02Icon, "ArrowUp");
export const AudioLines = make(AudioWave01Icon, "AudioLines");
export const Ban = make(BlockedIcon, "Ban");
export const Bold = make(TextBoldIcon, "Bold");
export const CalendarDays = make(Calendar03Icon, "CalendarDays");
export const Camera = make(Video01Icon, "Camera");
export const CameraOff = make(VideoOffIcon, "CameraOff");
export const Check = make(Tick02Icon, "Check");
export const CheckCircle2 = make(CheckmarkCircle02Icon, "CheckCircle2");
export const ChevronDown = make(ArrowDown01Icon, "ChevronDown");
export const ChevronLeft = make(ArrowLeft01Icon, "ChevronLeft");
export const ChevronRight = make(ArrowRight01Icon, "ChevronRight");
export const ChevronUp = make(ArrowUp01Icon, "ChevronUp");
export const ChevronsDownUp = make(ArrowShrink02Icon, "ChevronsDownUp");
export const ChevronsLeft = make(ArrowLeftDoubleIcon, "ChevronsLeft");
export const ChevronsUpDown = make(UnfoldMoreIcon, "ChevronsUpDown");
export const Circle = make(CircleIcon, "Circle");
export const CircleAlert = make(AlertCircleIcon, "CircleAlert");
export const CircleCheck = make(CheckmarkCircle02Icon, "CircleCheck");
export const CircleDot = make(RecordIcon, "CircleDot");
export const CircleX = make(CancelCircleIcon, "CircleX");
export const Clapperboard = make(Video02Icon, "Clapperboard");
export const Clock = make(Clock01Icon, "Clock");
export const Clock3 = make(Clock01Icon, "Clock3");
export const Code = make(SourceCodeIcon, "Code");
export const Cookie = make(CookieIcon, "Cookie");
export const Copy = make(Copy01Icon, "Copy");
export const CornerDownRight = make(ArrowMoveDownRightIcon, "CornerDownRight");
export const Cpu = make(CpuIcon, "Cpu");
export const Crop = make(CropIcon, "Crop");
export const Crosshair = make(Target02Icon, "Crosshair");
export const Download = make(Download04Icon, "Download");
export const Eraser = make(EraserIcon, "Eraser");
export const Eye = make(ViewIcon, "Eye");
export const FastForward = make(Forward01Icon, "FastForward");
export const File = make(File01Icon, "File");
export const FileArchive = make(FileZipIcon, "FileArchive");
export const FileCode2 = make(FileScriptIcon, "FileCode2");
export const FileImage = make(Image01Icon, "FileImage");
export const FilePlay = make(FileVideoIcon, "FilePlay");
export const FileText = make(File02Icon, "FileText");
export const Film = make(Film01Icon, "Film");
export const Folder = make(Folder01Icon, "Folder");
export const FolderOpen = make(FolderOpenIcon, "FolderOpen");
export const FolderPlus = make(FolderAddIcon, "FolderPlus");
export const FolderSync = make(FolderSyncIcon, "FolderSync");
export const GripVertical = make(DragDropVerticalIcon, "GripVertical");
export const Hash = make(HashtagIcon, "Hash");
export const Heading1 = make(Heading01Icon, "Heading1");
export const Heading2 = make(Heading02Icon, "Heading2");
export const Heading3 = make(Heading03Icon, "Heading3");
export const Info = make(InformationCircleIcon, "Info");
export const Italic = make(TextItalicIcon, "Italic");
export const KeyRound = make(Key01Icon, "KeyRound");
export const Link = make(Link01Icon, "Link");
export const Link2 = make(Link02Icon, "Link2");
export const List = make(LeftToRightListBulletIcon, "List");
export const ListOrdered = make(LeftToRightListNumberIcon, "ListOrdered");
export const ListVideo = make(PlayListIcon, "ListVideo");
export const Loader2 = make(Loading03Icon, "Loader2");
export const LoaderCircle = make(Loading03Icon, "LoaderCircle");
export const LogOut = make(Logout01Icon, "LogOut");
export const Maximize2 = make(ArrowExpand01Icon, "Maximize2");
export const Mic = make(Mic01Icon, "Mic");
export const MicOff = make(MicOff01Icon, "MicOff");
export const Minus = make(MinusSignIcon, "Minus");
export const Monitor = make(ComputerIcon, "Monitor");
export const Moon = make(Moon02Icon, "Moon");
export const MoreHorizontal = make(MoreHorizontalIcon, "MoreHorizontal");
export const MousePointer2 = make(Cursor01Icon, "MousePointer2");
export const MousePointerClick = make(CursorPointer01Icon, "MousePointerClick");
export const OctagonX = make(CancelCircleIcon, "OctagonX");
export const Paperclip = make(Attachment01Icon, "Paperclip");
export const Pause = make(PauseIcon, "Pause");
export const Pencil = make(PencilEdit02Icon, "Pencil");
export const Pilcrow = make(ParagraphIcon, "Pilcrow");
export const Pipette = make(ColorPickerIcon, "Pipette");
export const Play = make(PlayIcon, "Play");
export const Plus = make(PlusSignIcon, "Plus");
export const Quote = make(QuoteDownIcon, "Quote");
export const Redo2 = make(Redo02Icon, "Redo2");
export const RefreshCw = make(RefreshIcon, "RefreshCw");
export const Rewind = make(Backward01Icon, "Rewind");
export const RotateCcw = make(RotateLeft01Icon, "RotateCcw");
export const RotateCw = make(RotateRight01Icon, "RotateCw");
export const Scissors = make(Scissor01Icon, "Scissors");
export const Search = make(Search01Icon, "Search");
export const Server = make(ServerIcon, "Server");
export const SkipForward = make(NextIcon, "SkipForward");
export const SlidersHorizontal = make(SlidersHorizontalIcon, "SlidersHorizontal");
export const SmilePlus = make(SmileIcon, "SmilePlus");
export const Sparkles = make(SparklesIcon, "Sparkles");
export const SplitSquareVertical = make(LayoutTwoRowIcon, "SplitSquareVertical");
export const Square = make(SquareIcon, "Square");
export const SquareCode = make(CodeSquareIcon, "SquareCode");
export const Star = make(StarIcon, "Star");
export const Strikethrough = make(TextStrikethroughIcon, "Strikethrough");
export const Subtitles = make(SubtitleIcon, "Subtitles");
export const Sun = make(Sun03Icon, "Sun");
export const SunMoon = make(SunCloud02Icon, "SunMoon");
export const Trash2 = make(Delete02Icon, "Trash2");
export const TriangleAlert = make(Alert02Icon, "TriangleAlert");
export const Undo2 = make(Undo02Icon, "Undo2");
export const Unlink = make(Unlink01Icon, "Unlink");
export const Upload = make(Upload04Icon, "Upload");
export const Volume2 = make(VolumeHighIcon, "Volume2");
export const VolumeX = make(VolumeOffIcon, "VolumeX");
export const Wifi = make(Wifi01Icon, "Wifi");
export const WifiOff = make(WifiOff01Icon, "WifiOff");
export const X = make(Cancel01Icon, "X");
export const XCircle = make(CancelCircleIcon, "XCircle");
export const Timer = make(Timer02Icon, "Timer");
export const EyeOff = make(ViewOffIcon, "EyeOff");
export const ZoomIn = make(ZoomInAreaIcon, "ZoomIn");
export const Library = make(LibraryIcon, "Library");
export const LayoutGrid = make(GridViewIcon, "LayoutGrid");
export const HardDrive = make(HardDriveIcon, "HardDrive");
export const FolderVideo = make(FolderVideoIcon, "FolderVideo");
export const PlayCircle = make(PlayCircleIcon, "PlayCircle");
export const ArrowDownWideNarrow = make(SortingDownIcon, "ArrowDownWideNarrow");


export const CheckIcon = Check;
export const ChevronDownIcon = ChevronDown;
export const ChevronRightIcon = ChevronRight;
export const ChevronUpIcon = ChevronUp;
export const CircleCheckIcon = CircleCheck;
export const InfoIcon = Info;
export const Loader2Icon = Loader2;
export const OctagonXIcon = OctagonX;
export const TriangleAlertIcon = TriangleAlert;
export const XIcon = X;
