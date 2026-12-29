// The commands of the app by name: what the menu bar, the shortcuts (keymap.rs), the ribbon and the
// menus ask for, and whatever has the keys then does. What only a fixed key asks for (the caret's
// moves, a list's rows) is named beside the binding of that key.
use gpui_kit::*;

#[cfg(target_os = "macos")]
actions!(realtime_tex, [HideApp]);

// what the window does
actions!(
    realtime_tex,
    [
        NewProject,
        OpenProject,
        CloseProject,
        ShowTour,
        ShowAbout,
        NextRegion,
        PreviousRegion,
        Save,
        Quit,
        CloseTab,
        Export,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleSidebar,
        ToggleSource,
        Recompile,
        OpenSettings,
        ToggleInspector,
        ShowSettings,
        EditCells,
        ToggleTerminal,
        InsertLink,
        InsertPicture,
        InsertTable,
        InsertEquation,
        InsertFootnote,
        InsertCrossReference,
        InsertCitation,
        InsertPageBreak,
        InsertContents,
        InsertAbstract,
        InsertKeywords,
        InsertGraph,
        InsertDiagram,
        FitWidth,
        MinimizeWindow,
        ZoomWindow,
        ToggleFullScreen,
        SearchProject,
        CommandPalette,
        QuickOpen,
        GoToPage,
        GoBack,
        GoForward,
        ToggleBookmark,
        ShowBookmarks,
        GitStage,
        GitConflicts,
        GitHistory,
        GitDiff,
        ShowThreads,
        StartThread,
        SetReviewer,
        ReviewChanges,
        PageThumbnails,
        ContentLibrary,
        SaveContent,
        PasteSpreadsheet,
        DocumentHealth,
        VersionHistory,
        SaveCheckpoint,
    ]
);

// what the pages do
actions!(
    doc,
    [
        OpenFind,
        OpenReplace,
        FindNext,
        FindPrev,
        CloseFind,
        NextMisspelling,
        PastePlain,
        InsertMath,
        AddBlock,
        MoveParagraphUp,
        MoveParagraphDown,
        MoveBlockUp,
        MoveBlockDown,
        DuplicateBlock,
        FormatBold,
        FormatItalic,
        FormatUnderline,
        FontBigger,
        FontSmaller,
        Heading1,
        Heading2,
        Heading3,
        AlignLeft,
        AlignCenter,
        AlignRight,
        AlignJustify,
    ]
);

// what the project panel's files and headings do
actions!(
    project_panel,
    [FilterRows, RenameRow, DuplicateFiles, TrashFiles]
);
actions!(
    outline_panel,
    [
        PromoteHeading,
        DemoteHeading,
        MoveSectionUp,
        MoveSectionDown,
    ]
);
