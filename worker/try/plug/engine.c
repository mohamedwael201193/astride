// A small chess engine that computes in little memory: some 40 KiB that it writes, all in all.
// What a program writes on a borrowed server has to be home before anybody sees what it did, so one
// that writes all over 60 MiB, as engines with large tables do, is better off at home. This one goes.
//
// It reads a line and does as it says:
//   state MOVES          the board after these: its FEN, whether the side to move is in check, its legal moves
//   think MS OF MOVES    for so long about these moves (a,b,c); then "best MOVE SCORE"
//   ponder MOVES         about any move, until the next line comes
//   perft DEPTH MOVES    how many positions there are at that depth, which is known of some for sure
// What it is at is in the page given to it, written ten times a second: see `struct Says`.
#define _GNU_SOURCE
#include <fcntl.h>
#include <poll.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

enum { NONE, PAWN, KNIGHT, BISHOP, ROOK, QUEEN, KING };
enum { MATE = 30000, PLIES = 64, MOST = 256, ENTRIES = 1024 };

// Squares are 0x88: a1 is 0, h1 is 7, a8 is 112. A piece of Black is negative.
struct Board {
	int8_t at[128];
	int8_t side; // 1 White, -1 Black
	uint8_t castles; // 1 K, 2 Q, 4 k, 8 q
	int16_t ep; // the square behind a pawn that just went two, or -1
	uint8_t king[2]; // White's, Black's
	uint16_t half, full;
	int score; // material and places, White's, but for the kings
	int weight; // of the pieces that are left, for where a king is best
};
struct Move {
	uint8_t from, to, promotes, special; // special: 1 en passant, 2 castles
	int order;
};
struct Says {
	uint64_t nodes;
	int32_t depth, score, cpu, thinks;
	char best[8], now[8];
};
struct Entry {
	uint64_t key;
	uint8_t from, to, promotes;
};

static struct Says nowhere, *says = &nowhere;
static struct Entry known[ENTRIES];
static int liked[13][128];
static struct Move killers[PLIES];
static uint64_t nodes, spoke, until;
static int is_over, listens;

static const int worth[7] = {0, 100, 320, 330, 500, 900, 0};
static const int weighs[7] = {0, 0, 1, 1, 2, 4, 0};
static const int steps[7][9] = {{0}, {0}, {33, 31, 18, 14, -33, -31, -18, -14}, {17, 15, -17, -15}, {16, 1, -16, -1}, {17, 15, -17, -15, 16, 1, -16, -1}, {17, 15, -17, -15, 16, 1, -16, -1}};
// By rank and file as White sees them from below, the eighth rank first.
static const int8_t places[7][64] = {
	{0},
	{0, 0, 0, 0, 0, 0, 0, 0, 50, 50, 50, 50, 50, 50, 50, 50, 10, 10, 20, 30, 30, 20, 10, 10, 5, 5, 10, 25, 25, 10, 5, 5, 0, 0, 0, 20, 20, 0, 0, 0, 5, -5, -10, 0, 0, -10, -5, 5, 5, 10, 10, -20, -20, 10, 10, 5},
	{-50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 0, 0, 0, -20, -40, -30, 0, 10, 15, 15, 10, 0, -30, -30, 5, 15, 20, 20, 15, 5, -30, -30, 0, 15, 20, 20, 15, 0, -30, -30, 5, 10, 15, 15, 10, 5, -30, -40, -20, 0, 5, 5, 0, -20, -40, -50, -40, -30, -30, -30, -30, -40, -50},
	{-20, -10, -10, -10, -10, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 10, 10, 5, 0, -10, -10, 5, 5, 10, 10, 5, 5, -10, -10, 0, 10, 10, 10, 10, 0, -10, -10, 10, 10, 10, 10, 10, 10, -10, -10, 5, 0, 0, 0, 0, 5, -10, -20, -10, -10, -10, -10, -10, -10, -20},
	{0, 0, 0, 0, 0, 0, 0, 0, 5, 10, 10, 10, 10, 10, 10, 5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, 0, 0, 0, 5, 5, 0, 0, 0},
	{-20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 5, 5, 5, 0, -10, -5, 0, 5, 5, 5, 5, 0, -5, 0, 0, 5, 5, 5, 5, 0, -5, -10, 5, 5, 5, 5, 5, 0, -10, -10, 0, 5, 0, 0, 0, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20},
	{-30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -20, -30, -30, -40, -40, -30, -30, -20, -10, -20, -20, -20, -20, -20, -20, -10, 20, 20, 0, 0, 0, 0, 20, 20, 20, 30, 10, 0, 0, 10, 30, 20},
};

static uint64_t milliseconds(void)
{
	struct timespec now;
	clock_gettime(CLOCK_MONOTONIC, &now);
	return now.tv_sec * 1000ull + now.tv_nsec / 1000000;
}

// Of a piece on a square, for its own side.
static int place(int kind, int square, int side)
{
	int rank = square >> 4, file = square & 7;
	return places[kind][(side > 0 ? 7 - rank : rank) * 8 + file];
}

static void puts_on(struct Board *board, int square, int piece)
{
	int was = board->at[square];
	if (was && abs(was) != KING) {
		board->score -= (was > 0 ? 1 : -1) * (worth[abs(was)] + place(abs(was), square, was));
		board->weight -= weighs[abs(was)];
	}
	board->at[square] = piece;
	if (abs(piece) == KING)
		board->king[piece < 0] = square;
	else if (piece) {
		board->score += (piece > 0 ? 1 : -1) * (worth[abs(piece)] + place(abs(piece), square, piece));
		board->weight += weighs[abs(piece)];
	}
}

static int is_attacked(const struct Board *board, int square, int by)
{
	for (int file = -1; file <= 1; file += 2) {
		int from = square - 16 * by + file;
		if (!(from & 0x88) && board->at[from] == PAWN * by)
			return 1;
	}
	for (int i = 0; i < 8; i++) {
		int from = square + steps[KNIGHT][i];
		if (!(from & 0x88) && board->at[from] == KNIGHT * by)
			return 1;
		int step = steps[KING][i], piece = 0;
		from = square + step;
		if (!(from & 0x88) && board->at[from] == KING * by)
			return 1;
		while (!(from & 0x88) && !(piece = board->at[from]))
			from += step;
		if (!(from & 0x88) && (piece == QUEEN * by || piece == (i < 4 ? BISHOP : ROOK) * by))
			return 1;
	}
	return 0;
}

static int in_check(const struct Board *board, int side)
{
	return is_attacked(board, board->king[side < 0], -side);
}

static int add(struct Move *moves, int many, int from, int to, int promotes, int special)
{
	moves[many] = (struct Move){from, to, promotes, special, 0};
	return many + 1;
}

static int pawn_to(struct Move *moves, int many, int from, int to, int special)
{
	if ((to >> 4) % 7)
		return add(moves, many, from, to, 0, special);
	for (int kind = QUEEN; kind >= KNIGHT; kind--)
		many = add(moves, many, from, to, kind, 0);
	return many;
}

// All moves, but for those that leave one's own king attacked: `makes` finds these.
static int moves_of(const struct Board *board, struct Move *moves, int only_takes)
{
	int many = 0, side = board->side;
	for (int from = 0; from < 128; from = (from + 9) & ~8) {
		int piece = board->at[from] * side;
		if (piece <= 0)
			continue;
		if (piece == PAWN) {
			int to = from + 16 * side;
			if (!board->at[to] && (!only_takes || !((to >> 4) % 7))) {
				many = pawn_to(moves, many, from, to, 0);
				if ((from >> 4) == (side > 0 ? 1 : 6) && !board->at[to + 16 * side])
					many = add(moves, many, from, to + 16 * side, 0, 0);
			}
			for (int file = -1; file <= 1; file += 2)
				if (!((to + file) & 0x88)) {
					if (board->at[to + file] * side < 0)
						many = pawn_to(moves, many, from, to + file, 0);
					else if (to + file == board->ep)
						many = add(moves, many, from, to + file, 0, 1);
				}
			continue;
		}
		for (int i = 0; steps[piece][i]; i++)
			for (int to = from + steps[piece][i]; !(to & 0x88); to += steps[piece][i]) {
				int taken = board->at[to] * side;
				if (taken < 0 || (!taken && !only_takes))
					many = add(moves, many, from, to, 0, 0);
				if (taken || piece == KNIGHT || piece == KING)
					break;
			}
		if (piece == KING && !only_takes) {
			int may = side > 0 ? board->castles : board->castles >> 2;
			if (may && !in_check(board, side)) {
				if (may & 1 && !board->at[from + 1] && !board->at[from + 2] && !is_attacked(board, from + 1, -side))
					many = add(moves, many, from, from + 2, 0, 2);
				if (may & 2 && !board->at[from - 1] && !board->at[from - 2] && !board->at[from - 3] && !is_attacked(board, from - 1, -side))
					many = add(moves, many, from, from - 2, 0, 2);
			}
		}
	}
	return many;
}

static int keeps(int square)
{
	switch (square) {
	case 0: return ~2;
	case 4: return ~3;
	case 7: return ~1;
	case 112: return ~8;
	case 116: return ~12;
	case 119: return ~4;
	default: return ~0;
	}
}

// The board after the move; 0 if it leaves one's own king attacked.
static int makes(const struct Board *board, const struct Move *move, struct Board *after)
{
	int side = board->side, piece = board->at[move->from];
	*after = *board;
	after->half = abs(piece) == PAWN || board->at[move->to] ? 0 : board->half + 1;
	after->full += side < 0;
	after->ep = abs(piece) == PAWN && abs(move->to - move->from) == 32 ? (move->to + move->from) / 2 : -1;
	after->castles &= keeps(move->from) & keeps(move->to);
	after->side = -side;
	puts_on(after, move->from, 0);
	puts_on(after, move->to, move->promotes ? move->promotes * side : piece);
	if (move->special == 1)
		puts_on(after, move->to - 16 * side, 0);
	if (move->special == 2) {
		int is_short = move->to > move->from;
		puts_on(after, is_short ? move->to + 1 : move->to - 2, 0);
		puts_on(after, is_short ? move->to - 1 : move->to + 1, ROOK * side);
	}
	return !in_check(after, side);
}

static uint64_t key_of(const struct Board *board)
{
	uint64_t key = 0xcbf29ce484222325ull, words[16];
	memcpy(words, board->at, sizeof(words));
	for (int i = 0; i < 16; i += 2)
		key = (key ^ words[i]) * 0x9e3779b97f4a7c15ull, key ^= key >> 29;
	return (key ^ (uint64_t)(board->side + 2) << 8 ^ (uint64_t)board->castles << 16 ^ (uint64_t)(board->ep + 1) << 24) * 0x9e3779b97f4a7c15ull;
}

static int judges(const struct Board *board)
{
	int score = board->score;
	for (int black = 0; black < 2; black++) {
		int side = black ? -1 : 1, square = board->king[black];
		int file = square & 7, rank = square >> 4;
		// With few pieces left a king belongs in the middle, before that behind its pawns.
		int middle = 30 - 10 * (abs(2 * file - 7) / 2) - 10 * (abs(2 * rank - 7) / 2);
		int left = board->weight > 24 ? 24 : board->weight;
		score += side * (place(KING, square, side) * left + middle * (24 - left)) / 24;
	}
	return score * board->side;
}

static void tells(int depth)
{
	says->nodes = nodes;
	says->cpu = sched_getcpu();
	if (depth)
		says->depth = depth;
}

static void looks(void)
{
	uint64_t now = milliseconds();
	if (now >= until)
		is_over = 1;
	if (listens && poll(&(struct pollfd){0, POLLIN, 0}, 1, 0) > 0)
		is_over = 1;
	if (now - spoke >= 100) {
		spoke = now;
		tells(0);
	}
}

static int by_order(const void *one, const void *other)
{
	return ((const struct Move *)other)->order - ((const struct Move *)one)->order;
}

static void sorts(const struct Board *board, struct Move *moves, int many, int ply, const struct Entry *entry)
{
	for (int i = 0; i < many; i++) {
		struct Move *move = &moves[i];
		int piece = board->at[move->from], taken = move->special == 1 ? PAWN : abs(board->at[move->to]);
		if (entry && entry->from == move->from && entry->to == move->to && entry->promotes == move->promotes)
			move->order = 1 << 30;
		else if (taken || move->promotes)
			move->order = (1 << 28) + 16 * (worth[taken] + worth[move->promotes]) - abs(piece);
		else if (killers[ply].from == move->from && killers[ply].to == move->to)
			move->order = 1 << 27;
		else
			move->order = liked[piece + 6][move->to];
	}
	qsort(moves, many, sizeof(*moves), by_order);
}

static int calms(const struct Board *board, int alpha, int beta, int ply)
{
	struct Move moves[MOST];
	struct Board after;
	if (!(++nodes & 16383))
		looks();
	int best = judges(board);
	if (is_over || best >= beta || ply >= PLIES - 1)
		return best;
	alpha = best > alpha ? best : alpha;
	int many = moves_of(board, moves, 1);
	sorts(board, moves, many, ply, NULL);
	for (int i = 0; i < many; i++) {
		if (!makes(board, &moves[i], &after))
			continue;
		int score = -calms(&after, -beta, -alpha, ply + 1);
		if (is_over)
			return best;
		best = score > best ? score : best;
		alpha = score > alpha ? score : alpha;
		if (alpha >= beta)
			break;
	}
	return best;
}

static int searches(const struct Board *board, int depth, int alpha, int beta, int ply, int may_pass)
{
	struct Move moves[MOST];
	struct Board after;
	int checked = in_check(board, board->side);
	depth += checked;
	if (depth <= 0 || ply >= PLIES - 1)
		return calms(board, alpha, beta, ply);
	if (!(++nodes & 16383))
		looks();
	if (is_over)
		return 0;
	if (board->half >= 100)
		return 0;
	// One that is far ahead though the other side moves twice need not be looked at closely.
	if (may_pass && !checked && depth >= 3 && board->weight > 4 && abs(beta) < MATE - PLIES && judges(board) >= beta) {
		after = *board;
		after.side = -board->side;
		after.ep = -1;
		int score = -searches(&after, depth - 3, -beta, -beta + 1, ply + 1, 0);
		if (is_over)
			return 0;
		if (score >= beta && score < MATE - PLIES)
			return score;
	}
	uint64_t key = key_of(board);
	struct Entry *entry = &known[key % ENTRIES];
	int many = moves_of(board, moves, 0), legal = 0, best = -MATE;
	sorts(board, moves, many, ply, entry->key == key ? entry : NULL);
	for (int i = 0; i < many; i++) {
		struct Move *move = &moves[i];
		if (!makes(board, move, &after))
			continue;
		int quiet = !board->at[move->to] && !move->promotes && !move->special;
		int less = ++legal > 4 && depth >= 3 && quiet && !checked ? 1 + (legal > 12) : 0;
		int score = legal == 1 ? -searches(&after, depth - 1, -beta, -alpha, ply + 1, 1) : -searches(&after, depth - 1 - less, -alpha - 1, -alpha, ply + 1, 1);
		if (legal > 1 && less && score > alpha && !is_over)
			score = -searches(&after, depth - 1, -alpha - 1, -alpha, ply + 1, 1);
		if (legal > 1 && score > alpha && score < beta && !is_over)
			score = -searches(&after, depth - 1, -beta, -alpha, ply + 1, 1);
		if (is_over)
			return best;
		if (score <= best)
			continue;
		best = score;
		if (score <= alpha)
			continue;
		alpha = score;
		*entry = (struct Entry){key, move->from, move->to, move->promotes};
		if (alpha >= beta) {
			if (quiet) {
				killers[ply] = *move;
				int *likes = &liked[board->at[move->from] + 6][move->to];
				*likes += *likes < 1 << 24 ? depth * depth : 0;
			}
			break;
		}
	}
	return legal ? best : checked ? ply - MATE : 0;
}

static void named(const struct Move *move, char *name)
{
	sprintf(name, "%c%c%c%c", 'a' + (move->from & 7), '1' + (move->from >> 4), 'a' + (move->to & 7), '1' + (move->to >> 4));
	if (move->promotes)
		name[4] = " nbrq"[move->promotes - 1], name[5] = 0;
}

static int legal_of(const struct Board *board, struct Move *moves)
{
	struct Board after;
	int all = moves_of(board, moves, 0), many = 0;
	for (int i = 0; i < all; i++)
		if (makes(board, &moves[i], &after))
			moves[many++] = moves[i];
	return many;
}

static int find(const struct Board *board, const char *name, struct Move *found)
{
	struct Move moves[MOST];
	char its[8];
	for (int many = legal_of(board, moves), i = 0; i < many; i++) {
		named(&moves[i], its);
		if (!strcmp(its, name)) {
			*found = moves[i];
			return 1;
		}
	}
	return 0;
}

static void begins(struct Board *board)
{
	static const int8_t back[8] = {ROOK, KNIGHT, BISHOP, QUEEN, KING, BISHOP, KNIGHT, ROOK};
	memset(board, 0, sizeof(*board));
	board->side = 1, board->castles = 15, board->ep = -1, board->full = 1;
	for (int file = 0; file < 8; file++) {
		puts_on(board, file, back[file]);
		puts_on(board, 16 + file, PAWN);
		puts_on(board, 96 + file, -PAWN);
		puts_on(board, 112 + file, -back[file]);
	}
}

// The board after the moves that are left of the line; 0 if one of them cannot be made.
static int plays(struct Board *board)
{
	struct Move move;
	struct Board after;
	begins(board);
	for (char *name; (name = strtok(NULL, " \n"));) {
		if (!find(board, name, &move) || !makes(board, &move, &after))
			return 0;
		*board = after;
	}
	return 1;
}

static uint64_t perft(const struct Board *board, int depth)
{
	struct Move moves[MOST];
	struct Board after;
	uint64_t all = 0;
	if (!depth)
		return 1;
	for (int many = moves_of(board, moves, 0), i = 0; i < many; i++)
		if (makes(board, &moves[i], &after))
			all += perft(&after, depth - 1);
	return all;
}

static void states(const struct Board *board)
{
	struct Move moves[MOST];
	char name[8];
	printf("state ");
	for (int rank = 7; rank >= 0; rank--) {
		int empty = 0;
		for (int file = 0; file < 8; file++) {
			int piece = board->at[rank * 16 + file];
			if (!piece) {
				empty++;
				continue;
			}
			if (empty)
				printf("%d", empty);
			empty = 0;
			putchar((piece > 0 ? ".PNBRQK" : ".pnbrqk")[abs(piece)]);
		}
		if (empty)
			printf("%d", empty);
		if (rank)
			putchar('/');
	}
	printf("|%c|", board->side > 0 ? 'w' : 'b');
	for (int i = 0; i < 4; i++)
		if (board->castles >> i & 1)
			putchar("KQkq"[i]);
	// Only where a pawn can really take it: else two boards that are the same would seem to differ.
	int many = legal_of(board, moves), takes = 0;
	for (int i = 0; i < many; i++)
		takes |= moves[i].special == 1;
	printf("|%d|%d|%d|", takes ? board->ep : -1, board->half, in_check(board, board->side));
	for (int i = 0; i < many; i++) {
		named(&moves[i], name);
		printf("%s%s", i ? " " : "", name);
	}
	putchar('\n');
}

static void thinks(const struct Board *board, struct Move *moves, int many, char *best, int *most)
{
	struct Board after;
	is_over = 0, nodes = 0, spoke = milliseconds();
	memset(liked, 0, sizeof(liked));
	memset(killers, 0, sizeof(killers));
	*says = (struct Says){.cpu = sched_getcpu(), .thinks = 1};
	*most = -MATE - 1;
	for (int depth = 1; depth < PLIES / 2 && !is_over; depth++) {
		int alpha = -MATE - 1, first = 0;
		for (int i = 0; i < many; i++) {
			if (!makes(board, &moves[i], &after))
				continue;
			named(&moves[i], says->now);
			int score = -searches(&after, depth - 1, -MATE - 1, -alpha, 1, 1);
			if (is_over)
				break;
			if (score > alpha) {
				alpha = score, first = i;
				// What was best at a depth is held against all others at the next.
				if (!i || score > *most || depth == 1) {
					named(&moves[i], best);
					strcpy(says->best, best);
					*most = says->score = score;
				}
			}
		}
		if (is_over)
			break;
		named(&moves[first], best);
		strcpy(says->best, best);
		*most = says->score = alpha;
		tells(depth);
		struct Move front = moves[first];
		memmove(moves + 1, moves, first * sizeof(front));
		moves[0] = front;
	}
	tells(0);
}

int main(int count, char **words)
{
	static char line[1 << 14], of[1 << 12];
	struct Board board;
	struct Move moves[MOST];
	if (count > 1) {
		int page = open(words[1], O_RDWR | O_CREAT, 0600);
		if (page < 0 || ftruncate(page, 4096) || (says = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, page, 0)) == MAP_FAILED) {
			perror(words[1]);
			return 1;
		}
	}
	setvbuf(stdin, NULL, _IONBF, 0);
	while (fgets(line, sizeof(line), stdin)) {
		char best[8] = "", *what = strtok(line, " \n"), *number = NULL, *these = NULL;
		int many = 0, score = 0;
		if (!what)
			continue;
		int is_think = !strcmp(what, "think"), is_ponder = !strcmp(what, "ponder"), is_perft = !strcmp(what, "perft");
		if (is_think || is_perft)
			number = strtok(NULL, " \n");
		if (is_think && (these = strtok(NULL, " \n")))
			snprintf(of, sizeof(of), "%s", these);
		if (((is_think || is_perft) && !number) || (is_think && !these) || !plays(&board)) {
			printf("no such move\n");
		} else if (is_perft) {
			printf("perft %lu\n", (unsigned long)perft(&board, atoi(number)));
		} else if (is_think || is_ponder) {
			many = is_think ? 0 : legal_of(&board, moves);
			for (char *left = of, *name; is_think && (name = strsep(&left, ","));)
				many += find(&board, name, &moves[many]);
			listens = is_ponder;
			until = is_think ? milliseconds() + strtoul(number, NULL, 10) : UINT64_MAX;
			if (many)
				thinks(&board, moves, many, best, &score);
			// It has seen all there is: whoever asked for so long gets it then, and not before.
			while (is_think && milliseconds() < until)
				usleep(1000 * (until - milliseconds()) + 1);
			says->thinks = 0;
			if (is_think)
				printf("best %s %d\n", many ? best : "none", score);
		} else {
			states(&board);
		}
		fflush(stdout);
	}
	return 0;
}
