/* Phase 49B fixture: accepted surface. */
typedef struct Point { int x; int y; } Point;
typedef struct sqlite3 sqlite3;

#define SQLITE_OK 0

sqlite3 *sqlite3_open(const char *filename);
int abs(int x);
long ticks(void);
