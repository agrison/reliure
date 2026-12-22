package core

import "testing"

// readingTestBook inserts a minimal book and returns its id.
func readingTestBook(t *testing.T, db *DB) int64 {
	t.Helper()
	b := &Book{Title: "Book", Authors: []Contribution{{Author: Author{Name: "Author"}, Role: "aut"}}}
	if err := db.Books.Create(b); err != nil {
		t.Fatalf("create book: %v", err)
	}
	return b.ID
}

func TestReadingStateUpsert(t *testing.T) {
	db := newTestDB(t)
	id := readingTestBook(t, db)

	if err := db.Reading.UpsertState(ReadingState{BookID: id, Percent: 0.3, Status: "reading", LastReadAt: "2026-07-10"}); err != nil {
		t.Fatal(err)
	}
	// Re-sync with new progress overwrites, not duplicates.
	if err := db.Reading.UpsertState(ReadingState{BookID: id, Percent: 0.8, Status: "reading"}); err != nil {
		t.Fatal(err)
	}
	st, ok, err := db.Reading.State(id)
	if err != nil || !ok {
		t.Fatalf("State: ok=%v err=%v", ok, err)
	}
	if st.Percent != 0.8 {
		t.Errorf("percent = %v, want 0.8 (upsert)", st.Percent)
	}
}

func TestStatusCountsAndListByStatus(t *testing.T) {
	db := newTestDB(t)
	reading := readingTestBook(t, db)
	done := readingTestBook(t, db)
	if err := db.Reading.UpsertState(ReadingState{BookID: reading, Percent: 0.3, Pages: 200, Status: "reading"}); err != nil {
		t.Fatal(err)
	}
	if err := db.Reading.UpsertState(ReadingState{BookID: done, Percent: 1, Status: "complete"}); err != nil {
		t.Fatal(err)
	}

	counts, err := db.Reading.StatusCounts()
	if err != nil {
		t.Fatal(err)
	}
	if counts["reading"] != 1 || counts["complete"] != 1 || counts["abandoned"] != 0 {
		t.Errorf("counts = %v", counts)
	}

	// Pages round-trips.
	st, _, _ := db.Reading.State(reading)
	if st.Pages != 200 {
		t.Errorf("pages = %d, want 200", st.Pages)
	}

	inProgress, err := db.Books.ListByReadingStatus("reading")
	if err != nil {
		t.Fatal(err)
	}
	if len(inProgress) != 1 || inProgress[0].ID != reading {
		t.Errorf("ListByReadingStatus(reading) = %v", inProgress)
	}
}

func TestRatingMergePolicy(t *testing.T) {
	db := newTestDB(t)
	id := readingTestBook(t, db)

	// No manual rating → the device rating is mirrored in.
	if _, err := db.Reading.MergeDeviceState(ReadingState{BookID: id, Status: "reading", Percent: 0.2, Rating: 4}); err != nil {
		t.Fatal(err)
	}
	st, _, _ := db.Reading.State(id)
	if st.Rating != 4 || st.RatingManual {
		t.Fatalf("after device sync: rating=%d manual=%v, want 4/false", st.Rating, st.RatingManual)
	}

	// The user rates it 5 by hand → protected.
	if err := db.Reading.SetRating(id, 5); err != nil {
		t.Fatal(err)
	}
	if st, _, _ = db.Reading.State(id); st.Rating != 5 || !st.RatingManual {
		t.Fatalf("after manual rating: rating=%d manual=%v, want 5/true", st.Rating, st.RatingManual)
	}

	// A later device sync must NOT overwrite the manual rating (even a lower one),
	// while progress still advances.
	if _, err := db.Reading.MergeDeviceState(ReadingState{BookID: id, Status: "reading", Percent: 0.6, Rating: 2}); err != nil {
		t.Fatal(err)
	}
	if st, _, _ = db.Reading.State(id); st.Rating != 5 {
		t.Errorf("manual rating overwritten: rating=%d, want 5", st.Rating)
	}
	if st.Percent != 0.6 {
		t.Errorf("progress did not advance alongside protected rating: %v", st.Percent)
	}

	// Clearing the manual rating (0) reverts to device-driven: the next sync fills.
	if err := db.Reading.SetRating(id, 0); err != nil {
		t.Fatal(err)
	}
	if st, _, _ = db.Reading.State(id); st.Rating != 0 || st.RatingManual {
		t.Fatalf("after clear: rating=%d manual=%v, want 0/false", st.Rating, st.RatingManual)
	}
	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Status: "reading", Percent: 0.6, Rating: 3})
	if st, _, _ = db.Reading.State(id); st.Rating != 3 {
		t.Errorf("after re-enabling device rating: rating=%d, want 3", st.Rating)
	}
}

func TestMergeDeviceStateOneDirectional(t *testing.T) {
	db := newTestDB(t)
	id := readingTestBook(t, db)

	// Empty → device state is taken.
	if _, err := db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 0.3, Pages: 300, Status: "reading"}); err != nil {
		t.Fatal(err)
	}
	st, _, _ := db.Reading.State(id)
	if st.Percent != 0.3 {
		t.Fatalf("percent = %v, want 0.3", st.Percent)
	}

	// A more advanced device state moves it forward.
	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 0.7, Status: "reading"})
	if st, _, _ = db.Reading.State(id); st.Percent != 0.7 {
		t.Errorf("percent = %v, want 0.7 (advanced)", st.Percent)
	}

	// A LOWER device state must NOT roll it back.
	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 0.2, Status: "reading"})
	if st, _, _ = db.Reading.State(id); st.Percent != 0.7 {
		t.Errorf("percent = %v, want 0.7 (no rollback)", st.Percent)
	}

	// A manual "complete" outranks any partial device percentage.
	_ = db.Reading.UpsertState(ReadingState{BookID: id, Percent: 1, Status: "complete"})
	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 0.9, Status: "reading"})
	if st, _, _ = db.Reading.State(id); st.Status != "complete" {
		t.Errorf("status = %q, want complete (device 90%% must not downgrade)", st.Status)
	}

	// Even when not more advanced, the device teaches the page count if missing.
	other := readingTestBook(t, db)
	_ = db.Reading.UpsertState(ReadingState{BookID: other, Percent: 0.5, Status: "reading"}) // pages 0
	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: other, Percent: 0.4, Pages: 250, Status: "reading"})
	if st, _, _ = db.Reading.State(other); st.Pages != 250 || st.Percent != 0.5 {
		t.Errorf("state = %+v, want pages 250 kept percent 0.5", st)
	}
}

// KOReader pins percent_finished at 1 as soon as the last page is reached, and
// the status only becomes "complete" when the book is marked as read (by hand or
// by the end-of-book dialog) — often on a later sync. The merge must therefore
// upgrade the status even though the percentage did not move.
func TestMergeDeviceStateUpgradesStatusAtEqualProgress(t *testing.T) {
	db := newTestDB(t)
	id := readingTestBook(t, db)

	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 1, Status: "reading"})
	out, err := db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 1, Status: "complete"})
	if err != nil {
		t.Fatal(err)
	}
	if !out.Changed || !out.Status {
		t.Fatalf("outcome = %+v, want a status change", out)
	}
	if st, _, _ := db.Reading.State(id); st.Status != "complete" {
		t.Errorf("status = %q, want complete", st.Status)
	}

	// Re-syncing the same state changes nothing, and says why.
	out, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 1, Status: "complete"})
	if out.Changed || out.Reason == "" {
		t.Errorf("outcome = %+v, want unchanged with a reason", out)
	}

	// A device that fell back to "reading" must not downgrade a complete book.
	_, _ = db.Reading.MergeDeviceState(ReadingState{BookID: id, Percent: 1, Status: "reading"})
	if st, _, _ := db.Reading.State(id); st.Status != "complete" {
		t.Errorf("status = %q, want complete (no downgrade)", st.Status)
	}
}

func TestDeleteState(t *testing.T) {
	db := newTestDB(t)
	id := readingTestBook(t, db)
	_ = db.Reading.UpsertState(ReadingState{BookID: id, Percent: 0.5, Status: "reading"})
	if err := db.Reading.DeleteState(id); err != nil {
		t.Fatal(err)
	}
	if _, ok, _ := db.Reading.State(id); ok {
		t.Error("state should be gone after DeleteState")
	}
}

func TestReplaceAnnotationsIdempotent(t *testing.T) {
	db := newTestDB(t)
	id := readingTestBook(t, db)

	anns := []Annotation{
		{BookID: id, Text: "highlight one", Chapter: "Ch1", CreatedAt: "2026-07-09 10:00:00"},
		{BookID: id, Text: "highlight two", Note: "a note", CreatedAt: "2026-07-09 11:00:00"},
		// Exact duplicate of the first — dedup_key must collapse it.
		{BookID: id, Text: "highlight one", Chapter: "Ch1", CreatedAt: "2026-07-09 10:00:00"},
	}
	if err := db.Reading.ReplaceAnnotations(id, anns); err != nil {
		t.Fatal(err)
	}
	got, err := db.Reading.Annotations(id)
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 2 {
		t.Fatalf("got %d annotations, want 2 (dupe collapsed)", len(got))
	}

	// Replacing again with a smaller set reflects the device state exactly.
	if err := db.Reading.ReplaceAnnotations(id, anns[:1]); err != nil {
		t.Fatal(err)
	}
	got, _ = db.Reading.Annotations(id)
	if len(got) != 1 {
		t.Fatalf("got %d after replace, want 1", len(got))
	}

	counts, err := db.Reading.AnnotationCounts()
	if err != nil {
		t.Fatal(err)
	}
	if counts[id] != 1 {
		t.Errorf("count = %d, want 1", counts[id])
	}
}
