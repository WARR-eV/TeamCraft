// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;

namespace TeamCraft.Cad
{
    /// <summary>A property of a document that TeamCraft can fill in.</summary>
    public enum PropertyField
    {
        /// <summary>Part Number, from the item number.</summary>
        PartNumber,

        /// <summary>Revision Number, from the revision code.</summary>
        Revision,

        /// <summary>Description, from the revision's name (as TeamCraft compares it).</summary>
        Description,

        /// <summary>Title, from the revision's name.</summary>
        Title,

        /// <summary>Project, from the project group.</summary>
        Project,
    }

    /// <summary>One property that differs: what is there and what TeamCraft has.</summary>
    public sealed class PropertyRow
    {
        /// <summary>A difference.</summary>
        public PropertyRow(PropertyField field, string oldValue, string newValue, bool ticked, string? note = null)
        {
            Field = field;
            Old = oldValue;
            New = newValue;
            Ticked = ticked;
            Note = note;
        }

        /// <summary>Which property.</summary>
        public PropertyField Field { get; }

        /// <summary>What the document has; empty when nothing.</summary>
        public string Old { get; }

        /// <summary>What TeamCraft has.</summary>
        public string New { get; }

        /// <summary>Ticked when the dialog opens.</summary>
        public bool Ticked { get; }

        /// <summary>Why it is not ticked, when that needs a word.</summary>
        public string? Note { get; }

        /// <summary>The name Inventor shows.</summary>
        public string Label => Field switch
        {
            PropertyField.PartNumber => "Part Number",
            PropertyField.Revision => "Revision Number",
            _ => Field.ToString(),
        };
    }

    /// <summary>What the dialog shows for one document.</summary>
    public sealed class PropertyPlan
    {
        /// <summary>A document's differences, or why it is left alone.</summary>
        public PropertyPlan(string path, string? blocked, IReadOnlyList<PropertyRow> rows)
        {
            Path = path;
            Blocked = blocked;
            Rows = rows;
        }

        /// <summary>The document's file.</summary>
        public string Path { get; }

        /// <summary>Why nothing may be written into it; <c>null</c> when it may.</summary>
        public string? Blocked { get; }

        /// <summary>The differences.</summary>
        public IReadOnlyList<PropertyRow> Rows { get; }
    }

    /// <summary>The properties read from one document, or why it is left out.</summary>
    public sealed class PropertyRead
    {
        /// <summary>Read values.</summary>
        public PropertyRead(IReadOnlyDictionary<PropertyField, string> values) => Values = values;

        private PropertyRead(string skip)
        {
            Skip = skip;
            Values = new Dictionary<PropertyField, string>();
        }

        /// <summary>A document that is left alone, with the reason.</summary>
        public static PropertyRead LeftOut(string why) => new PropertyRead(why);

        /// <summary>Why it is left out.</summary>
        public string? Skip { get; }

        /// <summary>The properties.</summary>
        public IReadOnlyDictionary<PropertyField, string> Values { get; }
    }

    /// <summary>A write failed and could not be taken back: the document is partly changed.</summary>
    public sealed class PartlyWrittenException : Exception
    {
        /// <summary>The failed write and the failed undo.</summary>
        public PartlyWrittenException(Exception write, Exception undo)
            : base($"{write.Message} Undo failed: {undo.Message}", write)
        {
        }
    }

    /// <summary>Reads and writes the properties of open documents (the CAD shell).</summary>
    public interface IPropertyDocuments
    {
        /// <summary>Lets go of every document it holds; before a scan and when the dialog is gone.</summary>
        void Forget();

        /// <summary>Reads without changing the document.</summary>
        PropertyRead Read(string path);

        /// <summary>
        /// Writes all rows as one step, without saving. Throws when it cannot:
        /// a <see cref="PartlyWrittenException"/> when something stayed changed,
        /// anything else when nothing did.
        /// </summary>
        void Write(string path, IReadOnlyList<PropertyRow> rows);
    }
}
